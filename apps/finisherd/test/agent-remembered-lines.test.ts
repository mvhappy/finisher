// `finisher.remembered.json` one entry per line (#687 Q9): the server writes the file as valid
// version-1 JSON with each entry compact on its own line, leading commas, both lists always
// present, unknown top-level keys one per line after them, entries ordered by sha256 of their id,
// so concurrent remembers on two machines land in different gaps and git merges them line by line.
// Readers need no change (a two-space file reads the same); a file holding git conflict markers is
// skipped whole as `conflicted`, never parsed or resolved.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { encodeRemembered, withRemembered } from "../src/agent/rules-file.ts";
import { projectRules } from "../src/agent/trust.ts";

const text = (j: Parameters<typeof encodeRemembered>[0]) => encodeRemembered(j).toString("utf8");
const allow = (id: string, command = `fin:${id}.x`) => ({ id, effect: "allow", command });

describe("encodeRemembered", () => {
  test("empty lists: both present, each `[` and `]` on its own line", () => {
    expect(text({ version: 1, rules: [] })).toBe('{"version":1,"rules":[\n],"portable":[\n]\n}\n');
    expect(text({ version: 1, rules: [], portable: [] })).toBe('{"version":1,"rules":[\n],"portable":[\n]\n}\n');
  });

  test("one entry", () => {
    expect(text({ version: 1, rules: [allow("a")] })).toBe('{"version":1,"rules":[\n{"id":"a","effect":"allow","command":"fin:a.x"}\n],"portable":[\n]\n}\n');
  });

  test("many entries: leading commas, ordered by sha256(id) (d 18ac…, c 2e7d…, b 3e23…, a ca97…)", () => {
    expect(text({ version: 1, rules: ["a", "b", "c", "d"].map((i) => allow(i)), portable: [allow("01J"), allow("01M")] })).toBe(
      [
        '{"version":1,"rules":[',
        '{"id":"d","effect":"allow","command":"fin:d.x"}',
        ',{"id":"c","effect":"allow","command":"fin:c.x"}',
        ',{"id":"b","effect":"allow","command":"fin:b.x"}',
        ',{"id":"a","effect":"allow","command":"fin:a.x"}',
        '],"portable":[',
        '{"id":"01M","effect":"allow","command":"fin:01M.x"}',
        ',{"id":"01J","effect":"allow","command":"fin:01J.x"}',
        "]",
        "}",
        "",
      ].join("\n"),
    );
  });

  test("unknown keys kept: an entry's after id, effect, command in their order; top-level ones one per line; non-object entries as compact JSON", () => {
    const j = {
      version: 1,
      future: { x: [1, 2] },
      rules: [{ command: "fin:a", extra: true, id: "a", effect: "allow" }, "x", 7, { effect: "deny", command: "fin:z" }],
      portable: [{ id: "b", effect: "deny", command: "tool:Read(${project}/a)", note: "n" }],
      z: "last",
    };
    // Without a string id an entry sorts by the hash of its line: 7 (7902…), the id-less object (9e65…), "x" (ba2d…).
    expect(text(j)).toBe(
      [
        '{"version":1,"rules":[',
        "7",
        ',{"effect":"deny","command":"fin:z"}',
        ',"x"',
        ',{"id":"a","effect":"allow","command":"fin:a","extra":true}',
        '],"portable":[',
        '{"id":"b","effect":"deny","command":"tool:Read(${project}/a)","note":"n"}',
        "]",
        ',"future":{"x":[1,2]}',
        ',"z":"last"',
        "}",
        "",
      ].join("\n"),
    );
  });

  test("a portable that is no list is kept as it is, on its own line in its slot, and no empty list is made up", () => {
    expect(text({ version: 1, rules: [], portable: "nope", k: 1 })).toBe('{"version":1,"rules":[\n]\n,"portable":"nope"\n,"k":1\n}\n');
    expect(text({ version: 1, rules: [], portable: { a: 1 } })).toBe('{"version":1,"rules":[\n]\n,"portable":{"a":1}\n}\n');
  });

  const fixtures: Array<Record<string, unknown> & { rules: unknown[] }> = [
    { version: 1, rules: [] },
    { version: 1, rules: ["a", "b", "c", "d", "01J", "01K"].map((i) => allow(i)), portable: [allow("01M")] },
    { version: 1, rules: [{ id: "a", effect: "deny", command: "fin:a", where: { mode: "draft" } }, null, [1, "2"], { id: 3 }, allow("a", "fin:dup")], portable: "nope", future: [{ deep: { k: "\n" } }] },
    { rules: [allow("q")], version: 1, portable: [{ id: "p", effect: "allow", command: "tool:Read(${project}/x y)" }], zz: null },
  ];
  /** Lists in a fixed order (the encoder sorts them), and the always-present portable list. */
  const sortKey = (e: unknown) => JSON.stringify(e, e !== null && typeof e === "object" && !Array.isArray(e) ? Object.keys(e).sort() : undefined);
  const sorted = (l: unknown) => (Array.isArray(l) ? [...l].sort((x, y) => (sortKey(x) < sortKey(y) ? -1 : sortKey(x) > sortKey(y) ? 1 : 0)) : l);
  const normal = (j: Record<string, unknown>) => ({ ...j, rules: sorted(j.rules), portable: j.portable === undefined ? [] : sorted(j.portable) });

  test("round trip (up to entry order) and idempotence", () => {
    for (const j of fixtures) {
      const once = encodeRemembered(j);
      const back = JSON.parse(once.toString("utf8")) as Record<string, unknown> & { rules: unknown[] };
      expect(normal(back)).toEqual(normal(j));
      expect(encodeRemembered(back).equals(once)).toBe(true);
      // LF only.
      expect(once.includes("\r")).toBe(false);
    }
  });

  test("a newline, U+2028, U+2029 or U+0085 in a command never breaks its line", () => {
    const odd = { id: "o", effect: "allow", command: "fin:a\nb\r\u2028c\u2029d\u0085e" };
    const out = text({ version: 1, rules: [odd, allow("a")] });
    const lines = out.split(/\r\n|\n|\r|\u2028|\u2029|\u0085/);
    expect(lines).toHaveLength(7);
    expect(lines.filter((l) => l.includes('"o"'))).toHaveLength(1);
    expect(/[\u2028\u2029\u0085]/.test(out)).toBe(false);
    expect((JSON.parse(out) as { rules: unknown[] }).rules).toContainEqual(odd);
  });

  test("withRemembered writes the layout: a new file, and a two-space one rewritten", () => {
    const u = { field: "remember", instead: "", file: REMEMBERED_FILE };
    expect(withRemembered(undefined, [allow("a")], u).toString("utf8")).toBe(text({ version: 1, rules: [allow("a")] }));
    const twoSpace = Buffer.from(`${JSON.stringify({ version: 1, rules: [allow("b")], future: 1 }, null, 2)}\n`);
    expect(withRemembered(twoSpace, [allow("a")], u, [allow("c")]).toString("utf8")).toBe(text({ version: 1, rules: [allow("a"), allow("b")], portable: [allow("c")], future: 1 }));
  });
});

describe("reading the file", () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "remembered-lines-"));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));
  const TRUST = { projectId: "P", rulesHash: "none", trustedAt: 1 } as never;
  const write = (body: string | Buffer) => writeFileSync(join(dir, REMEMBERED_FILE), body);
  const read = () => projectRules(dir, TRUST).remembered;

  test("the canonical layout and the two-space form give the same rules and skips", () => {
    const j = { version: 1, rules: [allow("a"), { id: "g", effect: "deny", command: "fin:*" }, allow("b")], portable: [{ id: "p", effect: "deny", command: "tool:Read(${project}/a.md)" }] };
    write(`${JSON.stringify(j, null, 2)}\n`);
    const twoSpace = read();
    write(encodeRemembered(j));
    const canonical = read();
    const byId = <T extends { id?: string }>(l: readonly T[]) => [...l].sort((x, y) => String(x.id).localeCompare(String(y.id)));
    expect(byId(canonical.rules)).toEqual(byId(twoSpace.rules));
    expect(byId(canonical.skipped)).toEqual(byId(twoSpace.skipped));
    expect(canonical.rules.map((r) => r.id).sort()).toEqual(["a", "b", "p"]);
  });

  test("a file holding git conflict markers is skipped whole as conflicted", () => {
    write(['{"version":1,"rules":[', "<<<<<<< ours", '{"id":"a","effect":"deny","command":"fin:a"}', "=======", '{"id":"b","effect":"deny","command":"fin:b"}', ">>>>>>> theirs", '],"portable":[', "]", "}", ""].join("\n"));
    expect(read()).toMatchObject({ rules: [], skipped: [{ reason: "conflicted" }] });
    // Not a conflict: no such line (a `<<<<<<<` inside a string, past the start of a line).
    write(encodeRemembered({ version: 1, rules: [allow("a")], note: "<<<<<<< x" }));
    expect(read().skipped).toEqual([]);
  });

  test.skipIf(!hasGit())("git merges two remembers into different gaps cleanly, and the result reads", () => {
    const base = encodeRemembered({ version: 1, rules: [allow("d"), allow("a")] });
    // c (2e7d…) lands between d (18ac…) and a (ca97…); t (e3b9…) after a; a portable entry in the other list.
    const cases: Array<[Record<string, unknown> & { rules: unknown[] }, Record<string, unknown> & { rules: unknown[] }, string[]]> = [
      [{ version: 1, rules: [allow("d"), allow("a"), allow("c")] }, { version: 1, rules: [allow("d"), allow("a"), allow("t")] }, ["a", "c", "d", "t"]],
      [{ version: 1, rules: [allow("d"), allow("a"), allow("c")] }, { version: 1, rules: [allow("d"), allow("a")], portable: [{ id: "p", effect: "allow", command: "tool:Read(${project}/a)" }] }, ["a", "c", "d", "p"]],
    ];
    for (const [ours, theirs, ids] of cases) {
      const [o, b, t] = [join(dir, "ours"), join(dir, "base"), join(dir, "theirs")];
      writeFileSync(o, encodeRemembered(ours));
      writeFileSync(b, base);
      writeFileSync(t, encodeRemembered(theirs));
      // Exit 0: no conflict; the merge is written to `ours`.
      execFileSync("git", ["merge-file", o, b, t]);
      const merged = readFileSync(o);
      const j = JSON.parse(merged.toString("utf8")) as Record<string, unknown> & { rules: unknown[] };
      expect(encodeRemembered(j).equals(merged)).toBe(true);
      write(merged);
      expect(read().rules.map((r) => r.id).sort()).toEqual(ids);
    }
  });
});

function hasGit(): boolean {
  try {
    execFileSync("git", ["--version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}
