// User path rules on file tools are normalised (readiness audit AGENT-5; spec agent §7.4, D2):
// a `deny`/`ask` rule naming a file tool's path holds for every spelling of that path — `./`,
// `//`, `..`, `~`, a link, case where the file system folds it — and for a search (Grep, Glob,
// LS) whose root lies above the rule's folder. A remembered deny is a rule like any other.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { virtualFs } from "./support/virtual-fs.ts";

const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "local", source: "test", createdAt: 0 });
const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
const session = (mode: Session["mode"] = "draft") => ({ id: "S1", projectId: "P1", mode, role: "editor", provider: "openrouter" }) as unknown as Session;

let root: string;
let proj: string;
let ws: string;
let home: string;

beforeAll(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "agent-path-rules-")));
  proj = join(root, "proj");
  ws = join(proj, "workspace", "S1");
  home = join(root, "home");
  for (const d of [join(ws, "secret"), join(ws, "sub"), join(root, "dir", "deep"), join(root, "other"), join(home, "keys")]) mkdirSync(d, { recursive: true });
  for (const f of [join(ws, "secret", "a.txt"), join(ws, "notes.txt"), join(root, "dir", "x.txt"), join(root, "dir", "deep", "y.txt"), join(root, "other", "o.txt"), join(home, "keys", "k")]) writeFileSync(f, "x");
  symlinkSync(join(root, "dir"), join(ws, "l"));
  symlinkSync(join(root, "dir"), join(root, "alias"));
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

  test("a search whose root lies above or inside the rule's folder is denied (Grep, Glob, LS)", async () => {
    const rules = () => [rule("dir", "deny", `tool:Read(${root}/dir/*)`)];
    expect(await decide(rules(), "Grep", { pattern: "x", path: root })).toBe("deny");
    expect(await decide(rules(), "Grep", { pattern: "x", path: `${root}/dir` })).toBe("deny");
    expect(await decide(rules(), "Grep", { pattern: "x", path: `${root}/dir/deep` })).toBe("deny");
    expect(await decide(rules(), "Grep", { pattern: "x", path: "../../.." })).toBe("deny");
    expect(await decide(rules(), "Glob", { pattern: `${root}/**/*.txt` })).toBe("deny");
    expect(await decide(rules(), "Glob", { pattern: "**/*.txt", path: root })).toBe("deny");
    expect(await decide(rules(), "LS", { path: `${root}/` })).toBe("deny");
    // A search beside the folder is not.
    expect(await decide(rules(), "Grep", { pattern: "x", path: `${root}/other` })).toBe("allow");
    expect(await decide(rules(), "Glob", { pattern: "**/*.txt" })).toBe("allow");
    // A search rule of its own holds the same way.
    expect(await decide([rule("g", "deny", `tool:Grep(${root}/dir/*)`)], "Grep", { pattern: "x", path: root })).toBe("deny");
  });

  test("a path that does not normalise is never allowed past a path rule of its family", async () => {
    expect(await decide([rule("dir", "deny", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "a\0b" })).toBe("deny");
    expect(await decide([rule("dir", "ask", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "a\0b" })).toEqual({ ask: "dir" });
    expect(await decide([rule("dir", "deny", `tool:Read(${root}/dir/*)`)], "Read", { file_path: "x" }, { dirOf: null })).toBe("deny");
    // With no path rule, nothing changes.
    expect(await decide([], "Read", { file_path: "a\0b" })).toBe("allow");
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

describe("AGENT-5: case, where the file system folds it", () => {
  test("macOS: a rule's folder in another case is the same folder", async () => {
    const env = virtualFs("darwin", { "/Users/u/Secret/a.txt": "file", "/p/workspace/S1/n.txt": "file" });
    const rules = () => [rule("s", "deny", "tool:Read(/Users/u/Secret/*)")];
    for (const file_path of ["/users/u/secret/a.txt", "/USERS/U/SECRET/A.TXT", "/Users/u/Secret/a.txt"]) {
      expect(await decide(rules(), "Read", { file_path }, { platform: env, dirOf: "/p" }), file_path).toBe("deny");
    }
    expect(await decide(rules(), "Grep", { pattern: "x", path: "/USERS" }, { platform: env, dirOf: "/p" })).toBe("deny");
  });

  test("Windows: case and separators fold", async () => {
    const env = virtualFs("win32", { "C:\\Data\\Secret\\a.txt": "file", "C:\\p\\workspace\\S1\\n.txt": "file" });
    const rules = () => [rule("s", "deny", "tool:Read(C:\\Data\\Secret\\*)")];
    for (const file_path of ["c:\\data\\secret\\a.txt", "C:/DATA/SECRET/a.txt", "C:\\Data\\Other\\..\\Secret\\a.txt"]) {
      expect(await decide(rules(), "Read", { file_path }, { platform: env, dirOf: "C:\\p" }), file_path).toBe("deny");
    }
  });

  test("Linux: case is a different file", async () => {
    expect(await decide([rule("dir", "deny", `tool:Read(${root}/dir/*)`)], "Read", { file_path: `${root}/DIR/x.txt` })).toBe("allow");
  });
});
