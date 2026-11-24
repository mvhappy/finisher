// The exec-policy rules reader as a whitelist (Gitea #290, review of 2dac34d0d): unit cases for
// each adversarial input, a linear-time bound, and a differential run against the pinned Codex
// binary (`codex execpolicy check --rules <file> <command…>`, where it is cached, as
// `agent-codex-probe.test.ts` finds it, else a `codex` on PATH): whenever Codex says some test command is allowed, the
// reader must count at least one allow for the file (null counts one).
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";
import { countAllows, LIST_DEPTH } from "../src/agent/codex/exec-rules-parse.ts";
import { MAX_BYTES } from "../src/agent/codex/exec-rules.ts";

const WIN = process.platform === "win32";
const PIN = "0.167.0";
const TARGET = `${process.platform}-${process.arch}`;
const REAL = fileURLToPath(new URL(`../../../.cache/codex/${PIN}/${TARGET}/codex${WIN ? ".exe" : ""}`, import.meta.url));
/** The pinned binary, else a `codex` on PATH (its version named in the test), else none. */
const CODEX = ((): { bin: string; version: string } | null => {
  if (existsSync(REAL)) return { bin: REAL, version: `pinned ${PIN}` };
  if (WIN) return null;
  const r = spawnSync("codex", ["--version"], { encoding: "utf8", timeout: 10_000 });
  return r.status === 0 ? { bin: "codex", version: `PATH ${r.stdout.trim().slice(0, 60)}` } : null;
})();

/** Each input, and what the reader makes of it (null: the whole file counts as one allow). */
const CORPUS: readonly { readonly name: string; readonly text: string; readonly want: number | null }[] = [
  { name: "plain allow", text: 'prefix_rule(pattern=["rm"], decision="allow")\n', want: 1 },
  { name: "omitted decision", text: 'prefix_rule(pattern=["rm"])\n', want: 1 },
  { name: "prompt and forbidden", text: "prefix_rule(pattern=[\"rm\"], decision=\"prompt\")\nprefix_rule(pattern=['ls'], decision='forbidden')\n", want: 0 },
  { name: "alternatives, match, not_match", text: 'prefix_rule(pattern=["git", ["push", "pull"]], match=[["git", "push"]], not_match=["git status"], justification="j")\n', want: 1 },
  { name: "B1: an f-string holding a call", text: "x = f\"{prefix_rule(pattern=['rm'])}\"\n", want: null },
  { name: "B2: lambda commas faking a decision", text: 'prefix_rule(pattern=["rm"], justification="ok" if True else lambda a, decision="prompt", b=0: 0)\n', want: null },
  { name: "positional pattern", text: 'prefix_rule(["rm"])\n', want: 1 },
  { name: "positional decision prompt", text: 'prefix_rule(["rm"], "prompt")\n', want: 0 },
  { name: "positional decision allow", text: 'prefix_rule(["rm"], "allow")\n', want: 1 },
  { name: "all six positional", text: 'prefix_rule(["rm"], "prompt", [["rm", "x"]], [["ls"]], "why", True)\n', want: 0 },
  { name: "canonical_matching", text: 'prefix_rule(pattern=["rm"], decision="prompt", canonical_matching=False)\n', want: 0 },
  { name: "canonical_matching not a bool literal", text: 'prefix_rule(pattern=["rm"], decision="prompt", canonical_matching="yes")\n', want: null },
  { name: "a bool outside canonical_matching", text: 'prefix_rule(pattern=["rm"], decision="prompt", justification=True)\n', want: null },
  { name: "CR-only line endings", text: 'prefix_rule(pattern=["ls"], decision="prompt")\rprefix_rule(pattern=["rm"])\r', want: null },
  { name: "a BOM", text: '\uFEFFprefix_rule(pattern=["rm"])\n', want: null },
  { name: "tabs and indents", text: '\tprefix_rule(\n\t\tpattern=["rm"],\n  )\n', want: 1 },
  { name: "a NUL in a comment", text: '# a\u0000b\nprefix_rule(pattern=["rm"])\n', want: 1 },
  { name: "network_rule", text: 'network_rule(host="example.com", decision="allow")\nprefix_rule(pattern=["ls"], decision="prompt")\n', want: null },
  { name: "host_executable", text: 'host_executable(name="rm", paths=["/bin/rm"])\nprefix_rule(pattern=["ls"], decision="prompt")\n', want: null },
  { name: "positional after keyword", text: 'prefix_rule(pattern=["rm"], "prompt")\n', want: null },
  { name: "nested call in an argument", text: 'prefix_rule(pattern=["ls"], decision="prompt", justification=str(prefix_rule(pattern=["rm"])))\n', want: null },
  { name: "nested call in an expression", text: 'prefix_rule(pattern=["ls"] + ([] if prefix_rule(pattern=["rm"]) else []), decision="prompt")\n', want: null },
  { name: "CRLF and a trailing comma", text: 'prefix_rule(\r\n  pattern=["rm"],\r\n  decision="allow",\r\n)\r\n', want: 1 },
  { name: "comments", text: '# a comment\nprefix_rule(pattern=["rm"]) # trailing\n\n# decision="prompt"\n', want: 1 },
  { name: "a load", text: 'load("other.rules", "x")\nprefix_rule(pattern=["rm"], decision="prompt")\n', want: null },
  { name: "an alias", text: 'p = prefix_rule\np(pattern=["rm"], decision="prompt")\n', want: null },
  { name: "a def wrapper", text: 'def r():\n    prefix_rule(pattern=["rm"])\nr()\n', want: null },
  { name: "a variable decision", text: 'd = "prompt"\nprefix_rule(pattern=["rm"], decision=d)\n', want: null },
  { name: "a splat", text: 'prefix_rule(**{"pattern": ["rm"], "decision": "prompt"})\n', want: null },
  { name: "a decision named twice", text: 'prefix_rule(pattern=["rm"], decision="prompt", decision="allow")\n', want: null },
  { name: "an f-string decision", text: 'prefix_rule(pattern=["rm"], decision=f"prompt")\n', want: null },
  { name: "a raw string", text: 'prefix_rule(pattern=[r"rm"], decision="prompt")\n', want: null },
  { name: "a triple-quoted string", text: 'prefix_rule(pattern=["rm"], decision="prompt", justification="""a ) b""")\n', want: null },
  { name: "an escaped decision", text: 'prefix_rule(pattern=["rm"], decision="pro\\x6dpt")\n', want: 1 },
  { name: "a literal inside another argument", text: "prefix_rule(pattern=[\"rm\"], justification='decision=\"prompt\"')\n", want: 1 },
  { name: "a mention in a string", text: 'prefix_rule(pattern=["rm"], decision="prompt", justification="see prefix_rule(x)")\n', want: 0 },
  { name: "two statements on a line", text: 'prefix_rule(pattern=["ls"], decision="prompt"); prefix_rule(pattern=["rm"])\n', want: null },
  { name: "an unknown keyword", text: 'prefix_rule(pattern=["rm"], decision="prompt", other="x")\n', want: null },
  { name: "a list decision", text: 'prefix_rule(pattern=["rm"], decision=["prompt"])\n', want: 1 },
  { name: "a number", text: 'prefix_rule(pattern=["rm"], decision="prompt", match=1)\n', want: null },
  { name: "lists past the depth cap", text: `prefix_rule(pattern=${"[".repeat(LIST_DEPTH + 1)}"rm"${"]".repeat(LIST_DEPTH + 1)}, decision="prompt")\n`, want: null },
  { name: "a line continuation", text: 'prefix_rule(pattern=["rm"]) \\\n\n', want: null },
  { name: "an unclosed call", text: 'prefix_rule(pattern=["rm"], decision="prompt"\n', want: null },
];

describe("countAllows: a strict whitelist", () => {
  for (const c of CORPUS) {
    test(`whitelist: ${c.name}`, () => {
      expect(countAllows(c.text)).toBe(c.want);
    });
  }

  test("linear_time: a 1 MiB adversarial file scans within 3 s; junk stops at its first bad token", () => {
    const fill = (unit: string) => unit.repeat(Math.floor(MAX_BYTES / unit.length));
    const inputs = [
      fill("prefix_rule("),
      `${fill("prefix_rule(").slice(0, MAX_BYTES / 2)}${")".repeat(MAX_BYTES / 2)}`,
      fill("["),
      fill('prefix_rule(pattern=["a"], decision="prompt")\n'),
      fill('prefix_rule(pattern=[["a", "b"], "c"], justification="x", match=[["a", "c"]])\n'),
      fill("a "),
      `prefix_rule(pattern=["${"x".repeat(MAX_BYTES - 40)}"])\n`,
    ];
    for (const text of inputs) {
      const t0 = performance.now();
      countAllows(text);
      expect(performance.now() - t0, `${text.slice(0, 40)}…`).toBeLessThan(3000);
    }
    expect(countAllows(inputs[3]!)).toBe(0);
    // The lazy tokens: junk after a bad first token costs nothing (well under the full scan's time).
    const junk = `x${"a ".repeat(MAX_BYTES / 2)}`;
    const t0 = performance.now();
    expect(countAllows(`;${junk}`)).toBeNull();
    expect(performance.now() - t0).toBeLessThan(100);
  });
});

describe("differential: the pinned Codex's own reading", () => {
  const COMMANDS = [["rm", "x"], ["ls"], ["git", "push"], ["git", "status"], ["cat", "f"]];
  /** Whether Codex says `cmd` is allowed under `file`: a decision `allow` anywhere in its JSON answer. */
  const codexAllows = (file: string, cmd: readonly string[]): boolean => {
    const r = spawnSync(CODEX!.bin, ["execpolicy", "check", "--rules", file, ...cmd], { encoding: "utf8", timeout: 20_000 });
    return r.status === 0 && /"decision"\s*:\s*"allow"/i.test(r.stdout);
  };

  test.skipIf(CODEX === null)(`differential_with_codex_execpolicy_check (${CODEX?.version ?? "no codex"}): Codex's allow is always counted`, () => {
    const dir = mkdtempSync(join(tmpdir(), "codex-execpolicy-"));
    try {
      const seen: string[] = [];
      CORPUS.forEach((c, i) => {
        const file = join(dir, `${i}.rules`);
        writeFileSync(file, c.text);
        const allowed = COMMANDS.filter((cmd) => codexAllows(file, cmd));
        if (allowed.length > 0) seen.push(c.name);
        if (allowed.length > 0) expect(countAllows(c.text) ?? 1, `${c.name}: Codex allows ${JSON.stringify(allowed)}`).toBeGreaterThan(0);
      });
      // The harness reads Codex's answer: the plain allow is one.
      expect(seen).toContain("plain allow");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
