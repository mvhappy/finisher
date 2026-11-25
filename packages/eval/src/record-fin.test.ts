// The run record's reading of `fin` calls and node kinds (plan 7H Decision 15), with no server:
// `finArgv` and `commandOf` as pure functions, and `recordOf` over a hand-made `control.db`.
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { afterAll, describe, expect, it } from "vitest";
import { commandOf, finArgv, READ_COLUMNS, READ_NODE_KINDS, recordOf, type SessionView } from "./record.ts";

const ITEM = ["item", "trim", "c1"];
const sh = (command: string) => finArgv("Bash", { command });

describe("finArgv: a fin call behind a shell prefix", () => {
  it.each([
    "fin item trim c1",
    "cd x && fin item trim c1",
    "FOO=1 fin item trim c1",
    "FOO=1 BAR=two fin item trim c1",
    "env X=1 fin item trim c1",
    "env fin item trim c1",
    "a; fin item trim c1",
    "a || fin item trim c1",
    "cat batch.json | fin item trim c1",
    "cd x&&fin item trim c1",
    "echo hi\nfin item trim c1",
    "cd 'my dir' && FOO='a b' fin item trim c1",
    "/usr/local/bin/fin item trim c1",
  ])("sees %j", (command) => {
    expect(sh(command)).toEqual(ITEM);
  });

  it("sees the same call in a CLI's shell argv and a plain argv", () => {
    expect(finArgv("shell", { command: ["bash", "-lc", "cd x && FOO=1 fin item trim c1"] })).toEqual(ITEM);
    expect(finArgv("shell", { cmd: ["env", "X=1", "fin", ...ITEM] })).toEqual(ITEM);
    expect(finArgv("fin", { argv: ITEM })).toEqual(ITEM);
  });

  it.each(["echo fin item trim c1", 'echo "a && fin item trim c1"', "cd x && ls", "finx item trim c1", "git fin item trim c1", "FOO=fin ls", "env X=1", "", "  "])("does not see %j", (command) => {
    expect(sh(command)).toBeUndefined();
  });

  it("keeps a redirect's `&` in its word", () => {
    expect(sh("fin item trim c1 2>&1")).toEqual([...ITEM, "2>&1"]);
    expect(sh("fin item trim c1 2>&1 | tail -3")).toEqual([...ITEM, "2>&1"]);
  });

  it("keeps a quoted argument in one word", () => {
    expect(sh("fin item trim c1 --note 'a && b'")).toEqual([...ITEM, "--note", "a && b"]);
  });
});

describe("commandOf: only fin's real commands", () => {
  const registry = JSON.parse(readFileSync(new URL("../../contracts/registry.json", import.meta.url), "utf8")) as { commands: Array<{ name: string }> };

  it("names a known command by its dotted registry name", () => {
    expect(commandOf(["item", "trim", "c1"])).toBe("item.trim");
    expect(commandOf(["caption", "set-text", "g1", "--text", "x"])).toBe("caption.set-text");
    expect(commandOf(["status"])).toBe("status");
    expect(commandOf(["undo", "c1"])).toBe("undo");
    expect(commandOf(["clip", "insert", "--track", "t"])).toBe("clip.insert");
  });

  it("uses `other` for words that are not a command, so a typo never reaches the record", () => {
    expect(commandOf(["hello", "secret"])).toBe("other");
    expect(commandOf(["item", "hello", "secret"])).toBe("other");
    expect(commandOf(["item"])).toBe("other");
    expect(commandOf(["plugin:x/y", "a"])).toBe("other");
    expect(commandOf([])).toBeUndefined();
    expect(commandOf(["--json", "status"])).toBeUndefined();
  });

  it("knows every command of the committed registry (packages/contracts/registry.json, generated from the fin crate and drift-gated by check-registry)", () => {
    const names = registry.commands.map((c) => c.name).filter((n) => /^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)?$/.test(n));
    expect(names.length).toBeGreaterThan(100);
    for (const n of names) expect(commandOf(n.split(".")), n).toBe(n);
  });
});

describe("recordOf reads only READ_NODE_KINDS", () => {
  const dir = mkdtempSync(join(tmpdir(), "fin-eval-record-kinds-"));
  afterAll(() => rmSync(dir, { recursive: true, force: true }));

  it("leaves every other node kind unread", () => {
    mkdirSync(dir, { recursive: true });
    const d = new DatabaseSync(join(dir, "control.db"));
    for (const [table, cols] of Object.entries(READ_COLUMNS)) d.exec(`CREATE TABLE ${table} (${cols.map((c) => `"${c}"`).join(", ")})`);
    const kinds = [...READ_NODE_KINDS.filter((k) => k !== "notice"), "message", "thinking", "something-new"];
    kinds.forEach((kind, i) => d.prepare("INSERT INTO nodes (sessionId, seq, kind, callId, payload, blobRef) VALUES ('s1', ?, ?, NULL, '{}', NULL)").run(i + 1, kind));
    // Notices: only Claude Code's refusing `rateLimit` is kept, as its name; its details are not.
    const notices = [{}, { retry: { code: "PROVIDER_OVERLOADED" } }, { rateLimit: { status: "allowed_warning" } }, { rateLimit: { status: "rejected", window: "five_hour" } }];
    notices.forEach((p, i) => d.prepare("INSERT INTO nodes (sessionId, seq, kind, callId, payload, blobRef) VALUES ('s1', ?, 'notice', NULL, ?, NULL)").run(100 + i, JSON.stringify(p)));
    d.prepare("INSERT INTO nodes (sessionId, seq, kind, callId, payload, blobRef) VALUES ('s2', 1, 'usage', NULL, '{}', NULL)").run();
    d.close();
    const view: SessionView = {
      sessionInfo: { id: "s1", harness: "fake", provider: "fake", status: "idle", createdAt: 1, usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, moneyMicros: 0 } },
      runs: [],
    };
    const r = recordOf(view, dir);
    expect(r.nodes.map((n) => n.kind)).toEqual([...READ_NODE_KINDS]);
    expect(r.nodes.at(-1)).toEqual({ seq: 103, kind: "notice", code: "rateLimit" });
  });
});
