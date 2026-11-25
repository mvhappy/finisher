// Portable names (#687 P1): a target's portable name is its kernel-resolved real path under the
// project's real path, spelled `${project}/<relative, / separators>`; none for a target outside
// the project (a link out included), the project's protected state files and anything in a
// session's workspace. Case folds where the platform folds (Windows, macOS), exactly on Linux.
// A card naming such a target offers every scope again (`remember-scopes.ts`).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { scopesOf, subjectOf } from "../src/agent/approvals.ts";
import { cardPortable, expandPortable, isPortable, originOf, portableAt, portableName, portablePath } from "../src/agent/portable-names.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { PROJECT_STATE } from "../src/project-state.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";
import { holdProbeClock } from "./support/probe-clock.ts";

// The request probes' clock stands still in each test (#741, `holdProbeClock`): a decision never
// falls back to the fail-closed card because a probe missed its 100 ms wait under load.
holdProbeClock();

const ALL = ["session", "projectLocal", "project"];
const LOCAL = ["session", "projectLocal"];

describe("portablePath", () => {
  test("a path under the project's real path is ${project}/<relative>", () => {
    expect(portablePath("/home/u/proj/docs/a.md", "/home/u/proj", "linux")).toBe("${project}/docs/a.md");
    expect(portablePath("/home/u/proj/a.md", "/home/u/proj/", "linux")).toBe("${project}/a.md");
    expect(portablePath("/home/u/proj/x y/b(1).txt", "/home/u/proj", "linux")).toBe("${project}/x y/b(1).txt");
  });
  test("none outside the project, for the project itself or a sibling sharing its prefix", () => {
    for (const p of ["/home/u/other/a.md", "/home/u/proj", "/home/u/projx/a.md", "/home/u", "/etc/passwd"]) expect(portablePath(p, "/home/u/proj", "linux"), p).toBeUndefined();
  });
  test("none for the protected project state, at any depth below it, whatever its case", () => {
    expect(PROJECT_STATE).toContain(REMEMBERED_FILE);
    for (const s of PROJECT_STATE) {
      expect(portablePath(`/p/${s}`, "/p", "linux"), s).toBeUndefined();
      expect(portablePath(`/p/${s}/inner/x`, "/p", "linux"), s).toBeUndefined();
      expect(portablePath(`/p/${s.toUpperCase()}`, "/p", "linux"), s).toBeUndefined();
    }
    // A nested project's state is state too, at any depth (review of d866b2132).
    for (const p of ["/p/B/finisher.remembered.json", "/p/B/.finisher/x", "/p/B/C/ASSETS/a.png", "/p/docs/finisher.rules.json"]) expect(portablePath(p, "/p", "linux"), p).toBeUndefined();
    expect(portablePath("/p/assets2/a.png", "/p", "linux")).toBe("${project}/assets2/a.png");
  });
  test("none in any session's workspace (P4, #671); the workspace folder's own name and look-alikes are names", () => {
    for (const p of ["/p/workspace/S1/a.txt", "/p/workspace/S2/deep/b.txt", "/p/workspace/S1", "/p/Workspace/S1/a.txt"]) expect(portablePath(p, "/p", "linux"), p).toBeUndefined();
    expect(portablePath("/p/workspace", "/p", "linux")).toBe("${project}/workspace");
    // A `workspace` folder followed by anything, at any depth (a nested project's sessions; re-check of 4009ebf7d).
    for (const p of ["/p/B/workspace/S1/a.txt", "/p/B/C/Workspace/x/y", "/p/B/workspace/S1"]) expect(portablePath(p, "/p", "linux"), p).toBeUndefined();
    expect(portablePath("/p/B/workspace", "/p", "linux")).toBe("${project}/B/workspace");
    expect(portablePath("/p/workspaces/S1/a.txt", "/p", "linux")).toBe("${project}/workspaces/S1/a.txt");
  });
  test("Windows: a drive path with either slash, folded by case against the project; the name keeps the file's own spelling", () => {
    expect(portablePath("C:\\Users\\Me\\Proj\\Docs\\A.md", "c:\\users\\me\\proj", "win32")).toBe("${project}/Docs/A.md");
    expect(portablePath("C:/Users/Me/Proj/Docs/A.md", "C:\\Users\\Me\\Proj", "win32")).toBe("${project}/Docs/A.md");
    expect(portablePath("D:/Users/Me/Proj/a.md", "C:\\Users\\Me\\Proj", "win32")).toBeUndefined();
    expect(portablePath("C:/Users/Me/Proj/FINISHER.PROJECT.JSON", "C:/Users/Me/Proj", "win32")).toBeUndefined();
  });
  test("macOS folds case too; Linux compares exactly", () => {
    expect(portablePath("/Users/Me/Proj/a.md", "/users/me/proj", "darwin")).toBe("${project}/a.md");
    expect(portablePath("/home/u/Proj/a.md", "/home/u/proj", "linux")).toBeUndefined();
  });
  test("macOS: the data volume's /System/Volumes/Data names the same folders, on either side", () => {
    expect(portablePath("/System/Volumes/Data/Users/me/p/a.md", "/Users/me/p", "darwin")).toBe("${project}/a.md");
    expect(portablePath("/Users/me/p/a.md", "/System/Volumes/Data/Users/me/p", "darwin")).toBe("${project}/a.md");
    expect(portablePath("/System/Volumes/Data/Users/me/p/a.md", "/Users/me/p", "linux")).toBeUndefined();
  });
  test("no segment of dots and spaces only, or ending in a dot or a space (re-check of 4009ebf7d)", () => {
    for (const p of ["/p/x./a", "/p/a ", "/p/x /a", "/p/.../a", "/p/. /a", "/p/a/.. "]) expect(portablePath(p, "/p", "linux"), p).toBeUndefined();
    expect(portablePath("/p/.env", "/p", "linux")).toBe("${project}/.env");
  });
  test("a project whose real path holds a `*` is unmapped: nothing under it is named (review of d866b2132)", () => {
    expect(portablePath("/data/p*1/a.md", "/data/p*1", "linux")).toBeUndefined();
  });
});

describe("portableName", () => {
  test("tool:<Tool>(${project}/<relative>) when it fits the portable form exactly", () => {
    expect(portableName("Read", "/p/docs/a.md", "/p", "linux")).toBe("tool:Read(${project}/docs/a.md)");
    expect(portableName("apply_patch", "C:/P/src/a.rs", "C:\\P", "win32")).toBe("tool:apply_patch(${project}/src/a.rs)");
  });
  test("none for a name a rule cannot hold exactly: a `*`, a character outside the charset, too long, nothing to name", () => {
    for (const p of ["/p/a*.md", "/p/ä.md", "/p/a$b", "/p/a{b}", `/p/${"a".repeat(200)}`, "/q/a.md"]) expect(portableName("Read", p, "/p", "linux"), p).toBeUndefined();
  });
  test("none for a file whose name holds a `:` (a Linux or macOS name; a Windows stream elsewhere, #717)", () => {
    for (const [p, root, platform] of [["/p/a:b", "/p", "linux"], ["/p/x:y/a.md", "/p", "linux"], ["/Users/me/p/C:", "/Users/me/p", "darwin"]] as const) {
      expect(portablePath(p, root, platform), p).toBeUndefined();
      expect(portableName("Read", p, root, platform), p).toBeUndefined();
    }
  });
  test("none for a Windows device name in any segment (#751): such a card offers no project, as any unnameable card", () => {
    for (const [p, root, platform] of [["/p/NUL", "/p", "linux"], ["/p/a/con.txt", "/p", "linux"], ["/p/Aux/x.md", "/p", "linux"], ["/p/docs/NUL .txt", "/p", "linux"], ["C:/P/docs/com1.log", "C:\\P", "win32"], ["/Users/me/p/LPT9", "/Users/me/p", "darwin"]] as const) {
      expect(portablePath(p, root, platform), p).toBeUndefined();
      expect(portableName("Read", p, root, platform), p).toBeUndefined();
    }
    for (const p of ["/p/console", "/p/com10", "/p/nul_", "/p/aux-1"]) expect(portableName("Read", p, "/p", "linux"), p).toBe(`tool:Read(\${project}/${p.slice(3)})`);
    // A card that carries one anyway (an older server's) is not offered project.
    const subject = { command: "tool:Read(/p/a/con.txt)", portable: "tool:Read(${project}/a/con.txt)" };
    expect(cardPortable(subject, subject.command)).toBeUndefined();
    expect(scopesOf({ subject, sessionId: "S1" })).toEqual(LOCAL);
  });
});

describe("portableAt: the name recomputed from a card's host path at answer time", () => {
  let dir: string;
  let proj: string;
  beforeEach(() => {
    dir = realpathSync(mkdtempSync(join(tmpdir(), "portable-at-")));
    proj = join(dir, "proj");
    mkdirSync(join(proj, "docs"), { recursive: true });
    writeFileSync(join(proj, "docs", "a.md"), "a");
    mkdirSync(join(dir, "outside"));
    writeFileSync(join(dir, "outside", "o.md"), "o");
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  test("an existing file, and a new one (its folder's real path), are named", async () => {
    expect(await portableAt(`tool:Read(${join(proj, "docs", "a.md")})`, proj)).toBe("tool:Read(${project}/docs/a.md)");
    expect(await portableAt(`tool:Write(${join(proj, "docs", "new.md")})`, proj)).toBe("tool:Write(${project}/docs/new.md)");
  });
  test("a link inside the project to a file outside it has no name; a project folder behind a link is named by its real path", async () => {
    symlinkOrSkip(join(dir, "outside", "o.md"), join(proj, "docs", "out.md"), false);
    expect(await portableAt(`tool:Read(${join(proj, "docs", "out.md")})`, proj)).toBeUndefined();
    symlinkOrSkip(proj, join(dir, "alias"), true);
    expect(await portableAt(`tool:Read(${join(proj, "docs", "a.md")})`, join(dir, "alias"))).toBe("tool:Read(${project}/docs/a.md)");
  });
  test("a command that is no host-path file rule has none", async () => {
    for (const c of ["tool:Read(docs/a.md)", "tool:Bash(cat /p/a)", "render", "tool:Read(/p/*.md)"]) expect(await portableAt(c, proj), c).toBeUndefined();
  });
  test.runIf(process.platform !== "win32")("a real file whose name holds a `:` has none (#717)", async () => {
    writeFileSync(join(proj, "docs", "a:b.md"), "x");
    expect(await portableAt(`tool:Read(${join(proj, "docs", "a:b.md")})`, proj)).toBeUndefined();
  });
});

describe("cards", () => {
  const base = { tag: "provider.request", payload: {}, rule: "harness.ask", layer: "local" as const, sessionId: "S1" };
  test("a host-path card carrying its portable name offers every scope; without one, session and projectLocal", () => {
    expect(subjectOf({ ...base, command: "tool:Read(/p/docs/a.md)", portable: "tool:Read(${project}/docs/a.md)" })).toMatchObject({ portable: "tool:Read(${project}/docs/a.md)", rememberScopes: ALL });
    expect(subjectOf({ ...base, command: "tool:Read(/p/docs/a.md)" }).rememberScopes).toEqual(LOCAL);
  });
  test("a portable name that does not fit the card (another tool, not the form, a glob) is ignored", () => {
    for (const portable of ["tool:Write(${project}/docs/a.md)", "tool:Read(/p/docs/a.md)", "tool:Read(${project}/docs/*.md)", "tool:Read(${workspace}/a.md)", 7]) {
      const subject = { command: "tool:Read(/p/docs/a.md)", portable };
      expect(cardPortable(subject, "tool:Read(/p/docs/a.md)"), String(portable)).toBeUndefined();
      expect(scopesOf({ subject, sessionId: "S1" }), String(portable)).toEqual(LOCAL);
    }
  });
  test("a card whose host path no rule can hold but whose portable name can offers project only (review of d866b2132)", () => {
    const command = "tool:Read(/Users/me/Library/Mobile Documents/com~apple~CloudDocs/p/a.md)";
    expect(subjectOf({ ...base, command, portable: "tool:Read(${project}/a.md)" }).rememberScopes).toEqual(["project"]);
    expect(subjectOf({ ...base, command: `tool:Read(/p/${"x".repeat(200)}/a.md)`, portable: "tool:Read(${project}/a.md)" }).rememberScopes).toEqual(["project"]);
    // Without a portable name it offers what it did (the card itself says remember: false).
    expect(subjectOf({ ...base, command }).rememberScopes).toEqual(LOCAL);
  });
  test("a session's workspace stays session-only and a shell card local, whatever a subject claims", () => {
    expect(scopesOf({ subject: { command: "tool:Read(/p/workspace/S1/a.txt)", portable: "tool:Read(${project}/workspace/S1/a.txt)" }, sessionId: "S1" })).toEqual(["session"]);
    expect(scopesOf({ subject: { command: "tool:Bash(cat /p/a)", portable: "tool:Bash(${project}/a)" }, sessionId: "S1" })).toEqual(LOCAL);
    expect(scopesOf({ subject: { command: "tool:Read(/p/docs/a.md)", portable: "tool:Read(${project}/docs/a.md)", remember: false }, sessionId: "S1" })).toEqual([]);
  });
});

describe("rules", () => {
  const rule = (command: string, effect: Rule["effect"] = "deny"): Rule => ({ id: "r1", effect, command, layer: "project", source: REMEMBERED_FILE, createdAt: 0 });
  test("isPortable tells the portable form from any other command", () => {
    expect(isPortable("tool:Read(${project}/a.md)")).toBe(true);
    for (const c of ["tool:Read(/p/a.md)", "render", "tool:Read(${workspace}/a)"]) expect(isPortable(c), c).toBe(false);
  });
  test("a portable deny expands to this server's project real path, an exact path rule; its listing names the portable form", () => {
    const r = rule("tool:Read(${project}/docs/a.md)");
    const x = expandPortable(r, "/srv/p")!;
    expect(x.command).toBe("tool:Read(/srv/p/docs/a.md)");
    expect(originOf(x)).toBe(r);
    // Windows: a `C:\…` folder, then the entry's `/…` (path rules take both separators there).
    const w = expandPortable(r, "C:\\P")!;
    expect(w.command).toBe("tool:Read(C:\\P/docs/a.md)");
    // Expanded exactly: a name with an inner space is kept as it is, never trimmed.
    expect(expandPortable(rule("tool:Read(${project}/a b/c d)"), "/srv/p")!.command).toBe("tool:Read(/srv/p/a b/c d)");
    // A `$` in the folder is taken as it is (no replacement pattern).
    expect(expandPortable(r, "/srv/$&p")!.command).toBe("tool:Read(/srv/$&p/docs/a.md)");
    // A real path holding a `*` (the one glob character) is unmapped: the deny matches nothing.
    expect(expandPortable(r, "/data/p*1")).toBeUndefined();
    // Any other rule, and a portable allow (lifted by its portable name, never expanded), stays itself.
    const other = rule("tool:Read(/x)");
    expect(expandPortable(other, "/srv/p")).toBe(other);
    const allow = rule("tool:Read(${project}/docs/a.md)", "allow");
    expect(expandPortable(allow, "/srv/p")).toBe(allow);
    expect(originOf(other)).toBe(other);
  });
});
