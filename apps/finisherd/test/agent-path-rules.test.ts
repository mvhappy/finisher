// User path rules on file tools are normalised (readiness audit AGENT-5; spec agent §7.4, D2):
// a `deny`/`ask` rule naming a file tool's path holds for every spelling of that path — `./`,
// `//`, `..`, `~`, a link, case where the file system folds it — and for a search (Grep, Glob,
// LS) rooted at or inside the rule's folder (never above it); a rule with no folder part
// (`password*`, `**/.env`) meets every search in the workspace (owner, 2026-11-19, #284). A
// remembered deny is a rule like any other.
import { linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { foldFor, ruleFoldFor } from "../src/agent/cli-kernel.ts";
import { relativeName } from "../src/agent/builtin/workspace-names.ts";
import { manualClock } from "../src/agent/clock.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { exactlyRememberable, remember } from "../src/agent/remember.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { cardPath } from "./support/card-path.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";
import { virtualFs } from "./support/virtual-fs.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";
import { holdProbeClock } from "./support/probe-clock.ts";

// The request probes' clock stands still in each test (#741, `holdProbeClock`): a decision never
// falls back to the fail-closed card because a probe missed its 100 ms wait under load.
const probeClock = holdProbeClock();

const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "local", source: "test", createdAt: 0 });
const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
const session = (mode: Session["mode"] = "draft") => ({ id: "S1", projectId: "P1", mode, role: "editor", provider: "openrouter" }) as unknown as Session;

let root: string;
let proj: string;
let ws: string;
let home: string;
// A workspace reached through a link (`proj2/workspace/S1` -> `realws`), with a child link out of it.
let proj2: string;
let realws: string;

beforeAll(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "agent-path-rules-")));
  proj = join(root, "proj");
  ws = join(proj, "workspace", "S1");
  home = join(root, "home");
  for (const d of [join(ws, "secret"), join(ws, "sub"), join(root, "dir", "deep"), join(root, "other"), join(home, "keys")]) mkdirSync(d, { recursive: true });
  for (const f of [join(ws, "secret", "a.txt"), join(ws, "notes.txt"), join(ws, ".env"), join(root, "dir", "x.txt"), join(root, "dir", "deep", "y.txt"), join(root, "other", "o.txt"), join(home, "keys", "k")]) writeFileSync(f, "x");
  symlinkSync(join(root, "dir"), join(ws, "l"), DIR_LINK);
  symlinkSync(join(root, "dir"), join(root, "alias"), DIR_LINK);
  proj2 = join(root, "proj2");
  realws = join(root, "realws");
  mkdirSync(join(proj2, "workspace"), { recursive: true });
  mkdirSync(join(realws, "sub"), { recursive: true });
  symlinkSync(realws, join(proj2, "workspace", "S1"), DIR_LINK);
  symlinkSync(join(root, "other"), join(realws, "link"), DIR_LINK);
});
afterAll(() => rmSync(root, { recursive: true, force: true }));

const decide = (rules: Rule[], tool: string, input: unknown, o: { mode?: Session["mode"]; platform?: NodeJS.Platform | PathEnv; dirOf?: string | null } = {}) =>
  Effect.runPromise(
    providerPermissions({ rules: source(rules), dirOf: () => (o.dirOf === null ? undefined : (o.dirOf ?? proj)), home, ...(o.platform === undefined ? {} : { platform: o.platform }) }).decideProviderRequest(session(o.mode), { tool, input }),
  );

describe("AGENT-5: a deny rule on a file tool's path holds for every spelling", () => {
  test("`//`, `./`, `..` and a link reach the same file: denied", async () => {
    const rules = () => [rule("dir", "deny", `tool:Read(${root}/dir/*)`)];
    for (const file_path of [
      `${root}/dir/x.txt`,
      `${root}//dir/x.txt`,
      `${root}/dir/./x.txt`,
      `${root}/other/../dir/x.txt`,
      `${root}/dir/deep/../x.txt`,
      "../../../dir/x.txt",
      "l/x.txt",
      `${ws}/l/deep/y.txt`,
      `${root}/alias/x.txt`,
    ]) {
      expect(await decide(rules(), "Read", { file_path }), file_path).toBe("deny");
    }
    // Elsewhere stays allowed.
    expect(await decide(rules(), "Read", { file_path: `${root}/other/o.txt` })).toBe("allow");
    expect(await decide(rules(), "Read", { file_path: "notes.txt" })).toBe("allow");
  });

  test("a rule written with `~`, `..` or a link names the folder it resolves to", async () => {
    expect(await decide([rule("k", "deny", "tool:Read(~/keys/*)")], "Read", { file_path: `${home}/keys/k` })).toBe("deny");
    expect(await decide([rule("k", "deny", `tool:Read(${home}/keys/*)`)], "Read", { file_path: "~/keys/k" })).toBe("deny");
    expect(await decide([rule("d", "deny", `tool:Read(${root}/other/../dir/*)`)], "Read", { file_path: `${root}/dir/x.txt` })).toBe("deny");
    expect(await decide([rule("a", "deny", `tool:Read(${root}/alias/*)`)], "Read", { file_path: `${root}/dir/x.txt` })).toBe("deny");
  });

  test("a relative rule is the workspace's, as a relative path is", async () => {
    const rules = () => [rule("s", "deny", "tool:Read(secret/*)")];
    for (const file_path of ["secret/a.txt", "./secret/a.txt", "sub/../secret/a.txt", `${ws}/secret/a.txt`, `${ws}//secret//a.txt`]) {
      expect(await decide(rules(), "Read", { file_path }), file_path).toBe("deny");
    }
    expect(await decide(rules(), "Read", { file_path: "notes.txt" })).toBe("allow");
  });

  test("a remembered deny (the card's raw command) holds for every spelling of its path", async () => {
    const remembered = () => [rule("approval:A1", "deny", "tool:Read(./secret/a.txt)")];
    for (const file_path of ["./secret/a.txt", "secret/a.txt", "sub/../secret/a.txt", `${ws}/secret/a.txt`]) {
      expect(await decide(remembered(), "Read", { file_path }), file_path).toBe("deny");
    }
  });

  test("a search rooted at or inside the rule's folder is denied (Grep, Glob, LS)", async () => {
    const rules = () => [rule("dir", "deny", `tool:Read(${root}/dir/*)`)];
    expect(await decide(rules(), "Grep", { pattern: "x", path: `${root}/dir` })).toBe("deny");
    expect(await decide(rules(), "Grep", { pattern: "x", path: `${root}/dir/deep` })).toBe("deny");
    expect(await decide(rules(), "Grep", { pattern: "x", path: "l/deep" })).toBe("deny");
    expect(await decide(rules(), "Glob", { pattern: `${root}/dir/**/*.txt` })).toBe("deny");
    expect(await decide(rules(), "Glob", { pattern: "**/*.txt", path: `${root}/alias` })).toBe("deny");
    expect(await decide(rules(), "LS", { path: `${root}/dir/` })).toBe("deny");
    // A search beside the folder is not.
    expect(await decide(rules(), "Grep", { pattern: "x", path: `${root}/other` })).toBe("allow");
    // A search rule of its own holds the same way.
    expect(await decide([rule("g", "deny", `tool:Grep(${root}/dir/*)`)], "Grep", { pattern: "x", path: `${root}/dir/deep` })).toBe("deny");
  });

  test("a search rooted above the rule's folder is not matched (the stated residual, §7.4)", async () => {
    const rules = () => [rule("dir", "deny", `tool:Read(${root}/dir/*)`)];
    expect(await decide(rules(), "Grep", { pattern: "x", path: root })).toBe("allow");
    expect(await decide(rules(), "Grep", { pattern: "x", path: "../../.." })).toBe("allow");
    expect(await decide(rules(), "Glob", { pattern: `${root}/**/*.txt` })).toBe("allow");
    expect(await decide(rules(), "LS", { path: `${root}/` })).toBe("allow");
    // A literal prefix in the last segment names entries, not their folder.
    expect(await decide([rule("s", "deny", `tool:Read(${root}/dir/de*)`)], "Grep", { pattern: "x", path: `${root}/dir` })).toBe("allow");
    expect(await decide([rule("s", "deny", `tool:Read(${root}/dir/de*)`)], "Grep", { pattern: "x", path: `${root}/dir/deep` })).toBe("deny");
  });

  test("a single-file rule or a remembered deny leaves workspace searches alone", async () => {
    for (const r of [rule("env", "deny", "tool:Read(./.env)"), rule("approval:A1", "deny", "tool:Read(./secret/a.txt)"), rule("abs", "deny", `tool:Read(${ws}/.env)`)]) {
      for (const [tool, input] of [
        ["Grep", { pattern: "x" }],
        ["Grep", { pattern: "x", path: "." }],
        ["Glob", { pattern: "**/*" }],
        ["Glob", { pattern: "**/.env", path: ws }],
        ["LS", {}],
      ] as const) {
        expect(await decide([r], tool, input), `${r.command} ${tool} ${JSON.stringify(input)}`).toBe("allow");
      }
    }
    // The file itself is still denied, and a search rooted at it.
    expect(await decide([rule("env", "deny", "tool:Read(./.env)")], "Read", { file_path: ".env" })).toBe("deny");
    expect(await decide([rule("env", "deny", "tool:Read(./.env)")], "Grep", { pattern: "x", path: ".env" })).toBe("deny");
  });

  test("a Grep rule written on its search text without a `*` does not deny every search", async () => {
    // `password` names one path (the workspace's `password`), so only a search rooted there meets it.
    expect(await decide([rule("g", "deny", "tool:Grep(password)")], "Grep", { pattern: "TODO" })).toBe("allow");
    expect(await decide([rule("g", "deny", "tool:Grep(password)")], "Grep", { pattern: "TODO", path: "sub" })).toBe("allow");
    // Its text still matches as text (permissions.ts).
    expect(await decide([rule("g", "deny", "tool:Grep(password)")], "Grep", { pattern: "password" })).toBe("deny");
  });

  test("a path that does not normalise is never allowed past a path rule of its family", async () => {
    expect(await decide([rule("dir", "deny", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "a\0b" })).toBe("deny");
    expect(await decide([rule("dir", "ask", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "a\0b" })).toEqual({ ask: "dir" });
    expect(await decide([rule("dir", "deny", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "x" }, { dirOf: null })).toBe("deny");
    // With no path rule, nothing changes.
    expect(await decide([], "Read", { file_path: "a\0b" })).toBe("allow");
  });
});

describe("#284: a rule with no folder part meets every search in the workspace (owner, 2026-11-19)", () => {
  // Every rule shape whose literal part (up to its first `*`) names no folder.
  const FOLDERLESS = ["tool:Read(password*)", "tool:Read(*.key)", "tool:Read(**/.env)", "tool:Read(*)", "tool:Read(pass*word/x)", "tool:Grep(password*)", "tool:Glob(*.env)", "tool:LS(secret*)"];
  // Built per test: `ws` is set in beforeAll, after this block is collected.
  const AT_ROOT = () => [
    ["Grep", { pattern: "x" }],
    ["Grep", { pattern: "x", path: "." }],
    ["Grep", { pattern: "x", path: ws }],
    ["Glob", { pattern: "**/*" }],
    ["Glob", { pattern: "**/*.txt", path: "." }],
    ["Glob", { pattern: `${ws}/**/*` }],
    ["LS", {}],
  ] as const;
  const IN_SUB = () => [
    ["Grep", { pattern: "x", path: "sub" }],
    ["Grep", { pattern: "x", path: `${ws}/secret` }],
    ["Glob", { pattern: "sub/**/*" }],
    ["Glob", { pattern: "**/*", path: "sub" }],
    ["Glob", { pattern: `${ws}/secret/*.txt` }],
    ["LS", { path: "sub" }],
  ] as const;

  test("a search rooted at the workspace meets it: deny refuses it, ask asks", async () => {
    for (const command of FOLDERLESS) {
      for (const [tool, input] of AT_ROOT()) {
        expect(await decide([rule("f", "deny", command)], tool, input), `${command} ${tool} ${JSON.stringify(input)}`).toBe("deny");
      }
    }
    expect(await decide([rule("f", "ask", "tool:Read(password*)")], "Grep", { pattern: "x" })).toEqual({ ask: "f" });
    expect(await decide([rule("f", "ask", "tool:Read(password*)")], "Glob", { pattern: "**/*" })).toEqual({ ask: "f" });
  });

  test("a search rooted in a subfolder of the workspace meets it", async () => {
    for (const command of FOLDERLESS) {
      for (const [tool, input] of IN_SUB()) {
        expect(await decide([rule("f", "deny", command)], tool, input), `${command} ${tool} ${JSON.stringify(input)}`).toBe("deny");
      }
    }
  });

  test("its card names the search's root", async () => {
    const explain = Effect.runPromise(providerPermissions({ rules: source([rule("f", "deny", "tool:Read(password*)")]), dirOf: () => proj, home }).explain(session(), { tool: "Grep", input: { pattern: "x", path: "sub" } }));
    expect(await explain).toMatchObject({ decision: "deny", rule: "f", command: `tool:Grep(${cardPath(ws)}/sub)` });
  });

  test("a workspace reached through a link: a search rooted inside it meets the rule under either spelling", async () => {
    // `link` points out of the workspace; a search rooted at it is still a search inside the workspace, by both of its spellings.
    for (const path of [join(proj2, "workspace", "S1", "link"), join(realws, "link"), "link", join(proj2, "workspace", "S1", "sub"), join(realws, "sub"), join(proj2, "workspace", "S1")]) {
      expect(await decide([rule("k", "deny", "tool:Read(*.key)")], "Grep", { pattern: "x", path }, { dirOf: proj2 }), path).toBe("deny");
    }
    expect(await decide([rule("k", "deny", "tool:Read(*.key)")], "Grep", { pattern: "x", path: join(root, "other") }, { dirOf: proj2 })).toBe("allow");
  });

  test("a workspace that no longer resolves fails closed: a folder-less rule still meets a search", async () => {
    // `proj3/workspace/S1` was a link to `realws`, removed while the CLI still works in `realws`.
    const proj3 = join(root, "proj3");
    mkdirSync(join(proj3, "workspace"), { recursive: true });
    for (const path of [join(realws, "sub"), "sub"]) {
      expect(await decide([rule("k", "deny", "tool:Read(password*)")], "Grep", { pattern: "x", path }, { dirOf: proj3 }), path).toBe("deny");
    }
  });

  test("a search rooted outside the workspace does not meet it", async () => {
    for (const command of FOLDERLESS) {
      for (const [tool, input] of [
        ["Grep", { pattern: "x", path: `${root}/other` }],
        ["Grep", { pattern: "x", path: root }],
        // (A Glob with no `path` is also rooted at the workspace, its default, so it meets the rule.)
        ["Glob", { pattern: "**/*", path: `${root}/dir` }],
        ["LS", { path: `${home}/keys` }],
      ] as const) {
        expect(await decide([rule("f", "deny", command)], tool, input), `${command} ${tool} ${JSON.stringify(input)}`).toBe("allow");
      }
    }
  });

  test("a rule with a folder still does not meet a search rooted beside it or above it", async () => {
    for (const command of ["tool:Read(secret/*)", "tool:Read(./secret/*)", `tool:Read(${ws}/secret/*)`, "tool:Read(secret/password*)"]) {
      for (const [tool, input] of [
        ["Grep", { pattern: "x", path: "sub" }],
        ["Glob", { pattern: "sub/**/*" }],
        ["Glob", { pattern: "**/*", path: "sub" }],
        ["LS", { path: "sub" }],
        // Above it (the stated residual, §7.4).
        ["Grep", { pattern: "x" }],
        ["Glob", { pattern: "**/*" }],
      ] as const) {
        expect(await decide([rule("s", "deny", command)], tool, input), `${command} ${tool} ${JSON.stringify(input)}`).toBe("allow");
      }
      // At or inside it, as before.
      expect(await decide([rule("s", "deny", command)], "Grep", { pattern: "x", path: command.includes("password") ? "secret/password1" : "secret" }), command).toBe("deny");
    }
  });

  test("a name without a `*` is one path: a bare file name, as a remembered card's text can be, leaves workspace searches alone", async () => {
    for (const command of ["tool:Read(.env)", "tool:Read(notes.txt)", "tool:Grep(password)"]) {
      for (const [tool, input] of [...AT_ROOT(), ...IN_SUB()]) {
        expect(await decide([rule("approval:A1", "deny", command)], tool, input), `${command} ${tool} ${JSON.stringify(input)}`).toBe("allow");
      }
    }
    expect(await decide([rule("approval:A1", "deny", "tool:Read(.env)")], "Read", { file_path: ".env" })).toBe("deny");
  });

  test("Windows and macOS: the workspace folds as the file system folds it", async () => {
    const win = virtualFs("win32", { "C:\\p\\workspace\\S1\\src\\a.key": "file", "C:\\Data\\x": "file" });
    for (const path of ["c:\\P\\WORKSPACE\\s1\\src", "C:/p/workspace/S1", "src"]) {
      expect(await decide([rule("k", "deny", "tool:Read(*.key)")], "Grep", { pattern: "x", path }, { platform: win, dirOf: "C:\\p" }), path).toBe("deny");
    }
    expect(await decide([rule("k", "deny", "tool:Read(*.key)")], "Grep", { pattern: "x", path: "C:\\Data" }, { platform: win, dirOf: "C:\\p" })).toBe("allow");
    const mac = virtualFs("darwin", { "/p/workspace/S1/sub/a.key": "file", "/Users/u/x": "file" });
    expect(await decide([rule("k", "deny", "tool:Read(*.key)")], "Glob", { pattern: "**/*", path: "/P/Workspace/s1/SUB" }, { platform: mac, dirOf: "/p" })).toBe("deny");
    expect(await decide([rule("k", "deny", "tool:Read(*.key)")], "Glob", { pattern: "**/*", path: "/Users/u" }, { platform: mac, dirOf: "/p" })).toBe("allow");
  });

  test("a single file still meets its rule; elsewhere stays allowed", async () => {
    expect(await decide([rule("f", "deny", "tool:Read(**/.env)")], "Read", { file_path: `${ws}/.env` })).toBe("deny");
    expect(await decide([rule("f", "deny", "tool:Read(password*)")], "Read", { file_path: "notes.txt" })).toBe("allow");
  });
});

describe("AGENT-5: write rules", () => {
  test("an ask on a write path holds for every spelling and every write tool", async () => {
    const rules = () => [rule("w", "ask", `tool:Write(${root}/dir/*)`)];
    expect(await decide(rules(), "Write", { file_path: `${root}/dir/../dir/n.txt` })).toEqual({ ask: "w" });
    expect(await decide(rules(), "Write", { file_path: "l/n.txt" })).toEqual({ ask: "w" });
    expect(await decide(rules(), "Edit", { file_path: `${root}/dir/x.txt` })).toEqual({ ask: "w" });
    expect(await decide(rules(), "NotebookEdit", { notebook_path: `${root}//dir/n.ipynb` })).toEqual({ ask: "w" });
    expect(await decide(rules(), "Write", { file_path: "notes.txt" })).toBe("allow");
    // A write rule is not a read rule.
    expect(await decide(rules(), "Read", { file_path: `${root}/dir/x.txt` })).toBe("allow");
  });

  test("a deny on a write path denies an alias of it", async () => {
    const rules = () => [rule("w", "deny", "tool:Edit(secret/*)")];
    expect(await decide(rules(), "Write", { file_path: `${ws}/./secret/a.txt` })).toBe("deny");
    expect(await decide(rules(), "MultiEdit", { file_path: "sub/../secret/a.txt" })).toBe("deny");
  });
});

describe("#485: on Windows a file tool's card spells its path with `/`, so it can be remembered", () => {
  const env = virtualFs("win32", { "C:\\data\\x": "file", "C:\\data\\y": "file", "C:\\p\\workspace\\S1\\n.txt": "file" });
  /** The rules, the allows among `remembered` proven remembered in P1 (as `remember.ts` writes them). */
  const withLifts = (rules: Rule[], remembered: readonly string[] = []): RuleSource => {
    const allows = remembered.map((command, i): Rule => ({ id: `rem${i}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0 }));
    return { layers: () => ({ rules: [...rules, ...allows], projects: new Map(), lifts: { remembered: new Map(allows.map((a) => [a, { projectId: "P1" }])), projectIds: ["P1"] } }) };
  };
  const explain = (rules: RuleSource, file_path: string, finalAsk = false) =>
    Effect.runPromise(providerPermissions({ rules, dirOf: () => "C:\\p", home: "C:\\Users\\u", platform: env }).explain(session(), { tool: "Read", input: { file_path }, finalAsk }));
  const ASK = [rule("d", "ask", "tool:Read(C:/data/*)")];
  // Spellings of the same file: the virtual file system folds case, as Windows does.
  const SAME = ["C:\\data\\x", "C:/data/x", "c:/DATA/x", "c:\\Data\\X"];

  test("a path rule's card names `tool:Read(C:/data/x)`, which is exactly rememberable and lifts every spelling of that file only", async () => {
    const card = await explain(withLifts(ASK), "C:\\data\\x");
    expect(card).toMatchObject({ decision: "ask", reason: "rule", rule: "d", command: "tool:Read(C:/data/x)" });
    expect(card).not.toHaveProperty("remember");
    expect(exactlyRememberable(card.command)).toBe(true);
    for (const file_path of SAME) expect(await explain(withLifts(ASK, [card.command]), file_path), file_path).toMatchObject({ decision: "allow", reason: "sandbox" });
    // Another file asks, by its own name; the lift key never folds case (only the file system does).
    expect(await explain(withLifts(ASK, [card.command]), "C:\\data\\y")).toMatchObject({ decision: "ask", rule: "d", command: "tool:Read(C:/data/y)" });
    expect(await explain(withLifts(ASK, ["tool:Read(c:/DATA/x)"]), "C:\\data\\x")).toMatchObject({ decision: "ask", rule: "d" });
  });

  test("harness.ask and a bare ask name the same `/` spelling, and its remembered allow lifts them", async () => {
    const harness = await explain(withLifts([]), "C:\\data\\x", true);
    expect(harness).toMatchObject({ decision: "ask", reason: "harness", command: "tool:Read(C:/data/x)" });
    expect(harness).not.toHaveProperty("remember");
    for (const file_path of SAME) expect(await explain(withLifts([], [harness.command]), file_path, true), file_path).toMatchObject({ decision: "allow", reason: "remembered" });
    const bare = [rule("bare", "ask", "tool:Read")];
    expect(await explain(withLifts(bare), "c:/DATA/x")).toMatchObject({ decision: "ask", rule: "bare", command: "tool:Read(C:/data/x)" });
    expect(await explain(withLifts(bare, ["tool:Read(C:/data/x)"]), "c:/DATA/x")).toMatchObject({ decision: "allow" });
  });
});

describe("AGENT-5: case, where the file system folds it", () => {
  test("macOS: a rule's folder in another case is the same folder", async () => {
    const env = virtualFs("darwin", { "/Users/u/Secret/a.txt": "file", "/p/workspace/S1/n.txt": "file" });
    const rules = () => [rule("s", "deny", "tool:Read(/Users/u/Secret/*)")];
    for (const file_path of ["/users/u/secret/a.txt", "/USERS/U/SECRET/A.TXT", "/Users/u/Secret/a.txt"]) {
      expect(await decide(rules(), "Read", { file_path }, { platform: env, dirOf: "/p" }), file_path).toBe("deny");
    }
    expect(await decide(rules(), "Grep", { pattern: "x", path: "/USERS/U/SECRET" }, { platform: env, dirOf: "/p" })).toBe("deny");
    expect(await decide(rules(), "Grep", { pattern: "x", path: "/USERS" }, { platform: env, dirOf: "/p" })).toBe("allow");
  });

  test("Windows: case and separators fold", async () => {
    const env = virtualFs("win32", { "C:\\Data\\Secret\\a.txt": "file", "C:\\p\\workspace\\S1\\n.txt": "file" });
    const rules = () => [rule("s", "deny", "tool:Read(C:\\Data\\Secret\\*)")];
    for (const file_path of ["c:\\data\\secret\\a.txt", "C:/DATA/SECRET/a.txt", "C:\\Data\\Other\\..\\Secret\\a.txt"]) {
      expect(await decide(rules(), "Read", { file_path }, { platform: env, dirOf: "C:\\p" }), file_path).toBe("deny");
    }
  });

  test("Linux: deny and ask rules fold case whatever the volume, an over-match only (#589 gap 2)", async () => {
    // Over Linux's file system whatever the host's (a case-insensitive APFS folds `DIR` into `dir`, #261).
    const env = virtualFs("linux", { "/data/dir/x.txt": "file", "/data/DIR/x.txt": "file", "/p/workspace/S1/A.KEY": "file", "/p/workspace/S1/a.key": "file", "/p/workspace/S1/n.txt": "file" });
    const o = { platform: env, dirOf: "/p" } as const;
    // Two files on a case-sensitive volume: the rule meets both (on a casefold mount they are one).
    for (const file_path of ["/data/dir/x.txt", "/data/DIR/x.txt"]) expect(await decide([rule("dir", "deny", "tool:Read(/data/dir/*)")], "Read", { file_path }, o), file_path).toBe("deny");
    for (const file_path of ["a.key", "A.KEY", "/p/workspace/S1/A.KEY"]) expect(await decide([rule("keys", "deny", "tool:Read(*.key)")], "Read", { file_path }, o), file_path).toBe("deny");
    expect(await decide([rule("KEYS", "deny", "tool:Write(*.KEY)")], "Write", { file_path: "a.key", content: "x" }, o)).toBe("deny");
    // A search rooted inside a folder spelled in another case meets it too.
    expect(await decide([rule("dir", "deny", "tool:Read(/data/dir/*)")], "Grep", { pattern: "x", path: "/data/DIR" }, o)).toBe("deny");
    expect(await decide([rule("dir", "ask", "tool:Read(/data/dir/*)")], "Read", { file_path: "/data/DIR/x.txt" }, o)).toEqual({ ask: "dir" });
    // Elsewhere stays allowed.
    expect(await decide([rule("keys", "deny", "tool:Read(*.key)")], "Read", { file_path: "n.txt" }, o)).toBe("allow");
  });

  test("Linux: both Unicode forms of a name meet the rule (NFC, as ext4 casefold folds them; review O1)", async () => {
    const nfc = "/data/caf\u00e9";
    const nfd = "/data/cafe\u0301";
    const env = virtualFs("linux", { [`${nfc}/x.txt`]: "file", [`${nfd}/y.txt`]: "file", "/p/workspace/S1/n.txt": "file" });
    const o = { platform: env, dirOf: "/p" } as const;
    for (const [written, file_path] of [[nfc, `${nfd}/y.txt`], [nfd, `${nfc}/x.txt`], [nfc, `${nfc}/x.txt`], [nfc.toUpperCase(), `${nfd}/y.txt`]] as const) {
      expect(await decide([rule("cafe", "deny", `tool:Read(${written}/*)`)], "Read", { file_path }, o), `${written} ${file_path}`).toBe("deny");
    }
    expect(ruleFoldFor("linux")("CAFE\u0301")).toBe("caf\u00e9");
  });

  test("Linux: an allow stays exact, a remembered one lifts its own spelling only; the card names the file as resolved (#589 gap 2)", async () => {
    const env = virtualFs("linux", { "/p/workspace/S1/a.txt": "file", "/p/workspace/S1/A.TXT": "file" });
    const ASK = [rule("txt", "ask", "tool:Read(*.txt)")];
    const withLifts = (remembered: readonly string[]): RuleSource => {
      const allows = remembered.map((command, i): Rule => ({ id: `rem${i}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0 }));
      return { layers: () => ({ rules: [...ASK, ...allows], projects: new Map(), lifts: { remembered: new Map(allows.map((a) => [a, { projectId: "P1" }])), projectIds: ["P1"] } }) };
    };
    const explain = (rules: RuleSource, file_path: string) => Effect.runPromise(providerPermissions({ rules, dirOf: () => "/p", home: "/home/u", platform: env }).explain(session(), { tool: "Read", input: { file_path } }));
    // The ask meets the other case, and its card keeps the file's own spelling (never folded).
    expect(await explain(withLifts([]), "A.TXT")).toMatchObject({ decision: "ask", rule: "txt", command: "tool:Read(/p/workspace/S1/A.TXT)" });
    expect(await explain(withLifts(["tool:Read(/p/workspace/S1/a.txt)"]), "a.txt")).toMatchObject({ decision: "allow" });
    // The remembered allow of `a.txt` lifts nothing of `A.TXT` (another file on Linux).
    expect(await explain(withLifts(["tool:Read(/p/workspace/S1/a.txt)"]), "A.TXT")).toMatchObject({ decision: "ask", rule: "txt", command: "tool:Read(/p/workspace/S1/A.TXT)" });
    // A plain allow rule is no path rule: it never folds either, and lifts no ask.
    const plain: RuleSource = { layers: () => ({ rules: [...ASK, rule("ok", "allow", "tool:Read(/p/workspace/S1/a.txt)")], projects: new Map() }) };
    expect(await explain(plain, "A.TXT")).toMatchObject({ decision: "ask", rule: "txt" });
  });

  test("Linux: workspace naming keeps case (the rules' fold is theirs alone)", () => {
    expect(relativeName("tool:workspace_read(/P/WORKSPACE/S1/a.txt)", "/p/workspace/S1", "/p/workspace/S1", "linux")).toBeUndefined();
    expect(relativeName("tool:workspace_read(/p/workspace/S1/A.txt)", "/p/workspace/S1", "/p/workspace/S1", "linux")).toEqual({ command: "tool:workspace_read(./A.txt)", workspace: "real" });
    expect(foldFor("linux")("A.KEY")).toBe("A.KEY");
    expect(ruleFoldFor("linux")("A.KEY")).toBe("a.key");
    expect(ruleFoldFor("darwin")("/System/Volumes/Data/Users/A")).toBe(foldFor("darwin")("/System/Volumes/Data/Users/A"));
  });
});

describe("Batch M review: Windows, Codex patches, cards, cost", () => {
  test("Windows: `/` after the first `*` is a separator too", async () => {
    const env = virtualFs("win32", { "C:\\Data\\Secret\\a.txt": "file", "C:\\p\\workspace\\S1\\src\\x\\a.txt": "file" });
    const o = { platform: env, dirOf: "C:\\p" } as const;
    expect(await decide([rule("d", "deny", "tool:Read(C:/Data/*/a.txt)")], "Read", { file_path: "C:\\Data\\Secret\\a.txt" }, o)).toBe("deny");
    expect(await decide([rule("d", "deny", "tool:Read(C:/Data/*/a.txt)")], "Read", { file_path: "c:/data/secret/A.TXT" }, o)).toBe("deny");
    for (const file_path of ["src\\x\\a.txt", "src/x/a.txt", "C:\\p\\workspace\\S1\\src\\x\\a.txt"]) {
      expect(await decide([rule("s", "deny", "tool:Read(src/*/a.txt)")], "Read", { file_path }, o), file_path).toBe("deny");
    }
    expect(await decide([rule("s", "deny", "tool:Read(src/*/a.txt)")], "Read", { file_path: "src\\x\\b.txt" }, o)).toBe("allow");
  });

  const patch = (...changes: Array<[string, { type: "add" | "delete" } | { type: "update"; move_path: string | null }]>) => ({ changes: changes.map(([path, kind]) => ({ path, kind, diff: "" })) });

  test("Codex apply_patch: every path of the patch is a write", async () => {
    // An unrelated deny leaves a patch alone (it used to fail closed against every write rule).
    const etc = () => [rule("etc", "deny", "tool:Write(/etc/*)")];
    expect(await decide(etc(), "apply_patch", patch([`${ws}/notes.txt`, { type: "update", move_path: null }], ["new.txt", { type: "add" }]))).toBe("allow");
    // Any path denied denies the patch; a move into a denied folder too.
    const dir = () => [rule("dir", "deny", `tool:Edit(${root}/dir/*)`)];
    expect(await decide(dir(), "apply_patch", patch(["notes.txt", { type: "update", move_path: null }], [`${root}/dir/x.txt`, { type: "delete" }]))).toBe("deny");
    expect(await decide(dir(), "apply_patch", patch(["notes.txt", { type: "update", move_path: "l/moved.txt" }]))).toBe("deny");
    expect(await decide(dir(), "apply_patch", patch(["notes.txt", { type: "update", move_path: "sub/moved.txt" }]))).toBe("allow");
    // Any path asked asks.
    expect(await decide([rule("s", "ask", "tool:Write(secret/*)")], "apply_patch", patch(["notes.txt", { type: "add" }], ["./secret/b.txt", { type: "add" }]))).toEqual({ ask: "s" });
    // A path that does not normalise, or a patch naming none, still fails closed.
    expect(await decide(dir(), "apply_patch", patch(["notes.txt", { type: "add" }], ["a\0b", { type: "add" }]))).toBe("deny");
    expect(await decide(dir(), "apply_patch", { changes: [] })).toBe("deny");
    expect(await decide(dir(), "apply_patch", { changes: [{ path: 7, kind: { type: "add" } }] })).toBe("deny");
  });

  test("a fail-closed path rule's card carries the request's text, never a bare tool name", async () => {
    const explain = (rules: Rule[], tool: string, input: unknown, dirOf: string | null = proj) =>
      Effect.runPromise(providerPermissions({ rules: source(rules), dirOf: () => dirOf ?? undefined, home }).explain(session(), { tool, input }));
    expect(await explain([rule("dir", "ask", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "a\0b" })).toMatchObject({ decision: "ask", rule: "dir", command: "tool:Read(a\0b)" });
    expect(await explain([rule("dir", "deny", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "x" }, null)).toMatchObject({ decision: "deny", command: "tool:Read(x)" });
    expect(await explain([rule("dir", "ask", `tool:Write(${root}/dir/*)`)], "Write", { content: "x" })).toMatchObject({ decision: "ask", command: 'tool:Write({"content":"x"})' });
  });

  test("a bare tool-name command is never remembered", () => {
    const deps = { ruleStore: undefined as never, sessions: { get: () => session() }, dirOf: () => proj, audit: undefined as never, clock: manualClock(0) };
    for (const command of ["tool:Read", "tool:apply_patch", "tool:Bash"]) {
      const a = { id: "A1", sessionId: "S1", kind: "provider", status: "open", subject: { command }, argsHash: "h", requestedAt: 0, expiresAt: 1 } as const;
      for (const decision of ["allow", "deny"] as const) {
        expect(() => remember(deps, a, decision, "projectLocal", PEOPLE), command).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "notExact" }) }));
      }
    }
  });

  test("500 path rules: each rule's folder is resolved once, not on every decision", async () => {
    const entries: Record<string, "file"> = { "/p/workspace/S1/n.txt": "file" };
    for (let i = 0; i < 500; i++) entries[`/data/r${i}/f`] = "file";
    const base = virtualFs("linux", entries);
    let calls = 0;
    let ruleFolders = 0;
    const env: PathEnv = { ...base, realpath: (p) => (calls++, p.startsWith("/data/") && ruleFolders++, base.realpath(p)) };
    const rules = Array.from({ length: 500 }, (_, i) => rule(`r${i}`, "deny", `tool:Read(/data/r${i}/*)`));
    const pp = providerPermissions({ rules: source(rules), dirOf: () => "/p", home, platform: env });
    const run = (file_path: string) => Effect.runPromise(pp.decideProviderRequest(session(), { tool: "Read", input: { file_path } }));
    expect(await run("/data/r499/f")).toBe("deny");
    // The first decision a path rule takes resolves every rule's folder (`//`: the text rule does not decide first).
    expect(await run("/data//r499/f")).toBe("deny");
    expect(calls).toBeGreaterThanOrEqual(500);
    [calls, ruleFolders] = [0, 0];
    const times: number[] = [];
    for (let i = 0; i < 21; i++) {
      const t0 = performance.now();
      expect(await run("/p/workspace/S1/n.txt")).toBe("allow");
      times.push(performance.now() - t0);
    }
    // Only the request's own spelling touches the file system now (a few calls per decision).
    expect(calls / 21).toBeLessThan(5);
    expect(ruleFolders).toBe(0);
    const median = times.sort((a, b) => a - b)[10]!;
    console.log(`500 path rules, warm: median ${median.toFixed(2)} ms per decision`);
    // The test's claim is the call count above. The time (about 2 ms idle) is bounded only with
    // FIN_STRICT_TIMING=1, the repository's pattern (#410: a 23 ms median at load 9 on 6 cores).
    if (process.env.FIN_STRICT_TIMING === "1") expect(median).toBeLessThan(20);
  });

  describe("a Glob's probes cover every folder its walk reaches (#289 review r4, r5)", () => {
    /**
     * `base` with the mount `onMount` names never answering off the loop (`hung`) or answering
     * (alive); every synchronous call on the mount is counted.
     */
    const mounted = (base: PathEnv, onMount: (p: string) => boolean, hung: boolean) => {
      const calls = { sync: 0 };
      const wrapped = Object.fromEntries(
        Object.entries(base).map(([k, v]) => [k, typeof v !== "function" ? v : (...a: unknown[]) => (typeof a[0] === "string" && onMount(a[0]) && calls.sync++, (v as (...x: unknown[]) => unknown).apply(base, a))]),
      ) as unknown as PathEnv;
      const off = <T>(f: (p: string) => T) => (p: string) => (hung && onMount(p) ? new Promise<T>(() => {}) : Promise.resolve().then(() => f(p)));
      const env: PathEnv = { ...wrapped, realpathAsync: off((p) => base.realpath(p)), lstatAsync: off((p) => base.lstat(p)) };
      return { env, calls };
    };
    const under = (prefix: string, fold = false) => (p: string) => (fold ? p.toLowerCase().replaceAll("/", "\\") : p).startsWith(fold ? prefix.toLowerCase() : prefix);
    const win = () => virtualFs("win32", { "Z:\\archive\\report.txt": "file", "C:\\base\\offline\\a.txt": "file", "C:\\p\\workspace\\S1\\n.txt": "file", "C:\\Data\\x": "file" });
    type Case = { name: string; posix?: true; make: () => { fs: PathEnv; mount: (p: string) => boolean; input: Record<string, string>; rule: string; unrelated: string; dirOf: string; home: string } };
    const W = { fs: win(), dirOf: "C:\\p", home: "C:\\Users\\u", unrelated: "tool:Read(C:\\Data\\*)" };
    // POSIX names with a backslash or a colon need a real file system (the virtual one splits on backslashes).
    const P = (dir: string) => {
      const b = join(root, "probe-base");
      for (const d of [join(b, "\\folder"), join(b, "Z:folder"), join(b, "z", "folder")]) mkdirSync(d, { recursive: true });
      return { fs: hostEnv(), dirOf: proj, home, unrelated: `tool:Read(${root}/other/*)`, base: b, dir: join(b, dir) };
    };
    const cases: Case[] = [
      { name: "win32 Z:\\archive\\report.* (a dotted last segment)", make: () => ({ ...W, mount: under("z:", true), input: { pattern: "Z:\\archive\\report.*" }, rule: "tool:Read(Z:\\archive\\*)" }) },
      { name: "win32 Z:\\report.txt (a drive root)", make: () => ({ ...W, mount: under("z:", true), input: { pattern: "Z:\\report.txt" }, rule: "tool:Read(Z:\\*)" }) },
      { name: "win32 /z/archive/*.txt (the CLI's drive mapping)", make: () => ({ ...W, mount: under("z:", true), input: { pattern: "/z/archive/*.txt" }, rule: "tool:Read(Z:\\archive\\*)" }) },
      {
        name: "win32 bad./../offline/*.txt under C:\\base",
        make: () => ({ ...W, mount: under("c:\\base\\offline", true), input: { path: "C:\\base", pattern: "bad./../offline/*.txt" }, rule: "tool:Read(C:\\base\\offline\\*)" }),
      },
      { name: "posix \\folder/*.txt under a base", posix: true, make: () => { const c = P("\\folder"); return { ...c, mount: under(c.dir), input: { path: c.base, pattern: "\\folder/*.txt" }, rule: `tool:Read(${c.dir}/*)` }; } },
      { name: "posix Z:folder/*.txt under a base", posix: true, make: () => { const c = P("Z:folder"); return { ...c, mount: under(c.dir), input: { path: c.base, pattern: "Z:folder/*.txt" }, rule: `tool:Read(${c.dir}/*)` }; } },
      { name: "posix folder/ under a base (a trailing separator)", posix: true, make: () => { const c = P("z"); return { ...c, mount: under(c.dir), input: { path: c.dir, pattern: "folder/" }, rule: `tool:Read(${c.dir}/*)` }; } },
    ];
    type Made = ReturnType<Case["make"]>;
    const decideOn = (c: Made, env: PathEnv, command: string) =>
      Effect.runPromise(providerPermissions({ rules: source([rule("d", "deny", command)]), dirOf: () => c.dirOf, home: c.home, platform: env }).decideProviderRequest(session(), { tool: "Glob", input: c.input }));

    for (const k of cases) {
      test.skipIf(k.posix === true && process.platform === "win32")(k.name, async () => {
        const c = k.make();
        // Alive: the walk decides, by the rule: the matching one denies, an unrelated one allows.
        const alive = mounted(c.fs, c.mount, false);
        expect(await decideOn(c, alive.env, c.rule), "alive, matching").toBe("deny");
        expect(await decideOn(c, alive.env, c.unrelated), "alive, unrelated").toBe("allow");
        expect(alive.calls.sync, "the walk ran on the mount").toBeGreaterThan(0);
        // Hung: the probe does not answer, so the request fails closed (even an unrelated rule
        // denies) before any synchronous call on the mount.
        // Its timeout is what is tested, on the wall clock.
        probeClock.wall();
        const hung = mounted(c.fs, c.mount, true);
        expect(await decideOn(c, hung.env, c.unrelated), "hung, unrelated").toBe("deny");
        expect(hung.calls.sync, "no synchronous call on the hung mount").toBe(0);
      });
    }
  });

  test("a rule folder on a mount that never answers does not hold the decision, and its rule holds for every request (#289 review)", async () => {
    // A request path under the folder never answers either: its timeout is tested, on the wall clock.
    probeClock.wall();
    const base = virtualFs("linux", { "/mnt/off/x": "file", "/p/workspace/S1/n.txt": "file" });
    // The rule's folder never answers (a request path whose probe never answers fails closed
    // instead, `path-probe.ts`, `agent-lift-cost.test.ts`).
    const env: PathEnv = { ...base, realpathAsync: (p) => (p.replace(/\/+$/, "") === "/mnt/off" ? new Promise<string>(() => {}) : Promise.resolve(base.realpath(p))) };
    const pp = providerPermissions({ rules: source([rule("off", "deny", "tool:Read(/mnt/off/*)")]), dirOf: () => "/p", home, platform: env });
    const run = (file_path: string) => Effect.runPromise(pp.decideProviderRequest(session(), { tool: "Read", input: { file_path } }));
    // `//` so that the rule's text does not match first: the path rule decides.
    let t0 = performance.now();
    expect(await run("/mnt//off/x")).toBe("deny");
    expect(performance.now() - t0).toBeLessThan(1000);
    // The pending resolution is not waited for again.
    t0 = performance.now();
    expect(await run("/mnt//off/x")).toBe("deny");
    // Its match is uncertain (the folder may be a link anywhere): it holds for a workspace file too.
    expect(await run("/p/workspace/S1/n.txt")).toBe("deny");
    expect(performance.now() - t0).toBeLessThan(50);
  });
});

describe("#589: path rules match names, not identities (a stated residual, spec 7 §7.4)", () => {
  test("a hard link to a denied file under another name is another path: the rule does not hold for it", async () => {
    // Pinned on purpose: closing this residual (an identity check for user rules) must change it.
    const dir = join(root, "hard");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "a.key"), "secret");
    try {
      linkSync(join(dir, "a.key"), join(dir, "h.txt"));
    } catch {
      return; // a temp dir whose file system makes no hard links (exFAT, some network mounts)
    }
    const rules = [rule("keys", "deny", `tool:Read(${root}/hard/*.key)`)];
    expect(await decide(rules, "Read", { file_path: `${dir}/a.key` })).toBe("deny");
    expect(await decide(rules, "Read", { file_path: `${dir}/h.txt` })).toBe("allow");
  });
});
