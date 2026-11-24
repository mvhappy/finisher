// Path rules past the lift cap (#289 F1, `path-rules.ts` module docs "The cap"): a request past
// `MAX_TARGETS` targets, or an oversized one, is still spelled and matched path by path, so it
// meets only the rules its paths meet, but nothing about it is lifted; past `TARGETS_HARD_MAX`
// it fails closed. A rule whose folder never answered holds for every request (#289 review).
// Virtual I/O and a controlled probe clock throughout: the request probes' 100 ms wait never
// passes during a test, so it never decides a policy assertion here.
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { useProbeClock } from "../src/agent/path-probe.ts";
import { MAX_TARGETS, RESOLVE_TTL_MS, TARGETS_HARD_MAX } from "../src/agent/path-rules.ts";
import { providerPermissions, type ProviderRequest, TOOL_TEXT_MAX } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { flush, manualProbeClock } from "./support/probe-clock.ts";
import { virtualFs } from "./support/virtual-fs.ts";

const PROJ = "/v/proj";
const WS = `${PROJ}/workspace/S1`;
const HOME = "/v/home";
const KEY = `${HOME}/.ssh/id_ed25519`;

/** The workspace, the home's `.ssh`, `/v/dir` and its link `/v/alias`; `hung`: the link's asynchronous `realpath` never answers. */
function fs(hung = false): PathEnv {
  const base = virtualFs("linux", { [`${WS}/out`]: "dir", [`${HOME}/.ssh`]: "dir", "/v/dir": "dir", "/v/alias": { link: "/v/dir" } });
  if (!hung) return base;
  return { ...base, realpathAsync: async (p) => (p === "/v/alias" || p.startsWith("/v/alias/") ? new Promise<string>(() => {}) : base.realpath(p)) };
}

/**
 * The link's lookups wait until `release()`; `hang()` makes the next ones wait again, and
 * `retarget(dir)` points the link elsewhere for the lookups that answer after it. Counts them.
 */
function fsCtl() {
  const base = fs();
  let hung = true;
  let target = "/v/dir";
  const lookups = { alias: 0 };
  const waiting: (() => void)[] = [];
  const isAlias = (p: string) => p === "/v/alias" || p.startsWith("/v/alias/");
  const view = (p: string) => target + p.slice("/v/alias".length).replace(/\/$/, "");
  const env: PathEnv = {
    ...base,
    realpathAsync: async (p) => {
      if (!isAlias(p)) return base.realpath(p);
      lookups.alias++;
      return hung ? new Promise<string>((done) => waiting.push(() => done(view(p)))) : view(p);
    },
  };
  return {
    env,
    lookups,
    retarget: (dir: string) => {
      target = dir;
    },
    release: () => {
      hung = false;
      for (const go of waiting.splice(0)) go();
    },
    hang: () => {
      hung = true;
    },
  };
}

// The request probes' clock stands still: their wait never passes (their virtual I/O always answers).
let restoreClock: () => void;
beforeEach(() => {
  restoreClock = useProbeClock(manualProbeClock().clock);
});
afterEach(() => restoreClock());

const session = { id: "S1", projectId: "P1", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "user", source: "test", createdAt: 0 });
/** Rules, the allows among `remembered` proven remembered in P1. */
const source = (rules: Rule[], remembered: readonly string[] = []): RuleSource => {
  const allows = remembered.map((command, i): Rule => ({ id: `rem${i}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0 }));
  return { layers: () => ({ rules: [...rules, ...allows], projects: new Map(), lifts: { remembered: new Map(allows.map((a) => [a, { projectId: "P1" }])), projectIds: ["P1"] } }) };
};
const explain = (rules: RuleSource, req: ProviderRequest, env: PathEnv = fs()) => Effect.runPromise(providerPermissions({ rules, dirOf: () => PROJ, home: HOME, platform: env }).explain(session, req));

/** The workspace's `out/p<i>.txt` for each of `n` targets. */
const files = (n: number) => Array.from({ length: n }, (_, i) => `${WS}/out/p${i}.txt`);
const named = (paths: readonly string[]) => paths.map((p) => `tool:apply_patch(${p})`);
type Change = { path: string; kind: { type: string; move_path?: string }; diff: string };
const add = (path: string, diff = ""): Change => ({ path, kind: { type: "add" }, diff });
const patch = (changes: readonly (string | Change)[], finalAsk = false): ProviderRequest => ({
  tool: "apply_patch",
  input: { changes: changes.map((c) => (typeof c === "string" ? add(c) : c)) },
  ...(finalAsk ? { finalAsk: true } : {}),
});
const ssh = () => rule("ssh", "deny", "tool:Write(~/.ssh/**)");

describe("path rules are matched past MAX_TARGETS (#289 F1)", () => {
  test("a 17-file apply_patch in the workspace is not denied by deny tool:Write(~/.ssh/**)", async () => {
    expect(MAX_TARGETS).toBe(16);
    expect(await explain(source([ssh()]), patch(files(17)))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });

  test("a 17-file apply_patch whose 17th path is under ~/.ssh is denied", async () => {
    expect(await explain(source([ssh()]), patch([...files(16), KEY]))).toMatchObject({ decision: "deny", reason: "rule", rule: "ssh", command: `tool:apply_patch(${KEY})` });
  });

  test("past the cap nothing is lifted: a remembered allow of every target does not apply", async () => {
    const ask = rule("out", "ask", `tool:Write(${WS}/out/*)`);
    // At the cap each target's remembered allow lifts the path rule's ask.
    expect(await explain(source([ask], named(files(16))), patch(files(16)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // Past it the ask stands, and its card offers no remember.
    expect(await explain(source([ask], named(files(17))), patch(files(17)))).toMatchObject({ decision: "ask", reason: "rule", rule: "out", command: `tool:apply_patch(${WS}/out/p0.txt)`, remember: false });
    // An unrelated path rule still does not ask.
    expect(await explain(source([rule("ssh-ask", "ask", "tool:Write(~/.ssh/**)")], named(files(17))), patch(files(17)))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });

  test("a capped patch's move_path is matched too, under finalAsk", async () => {
    const move = (to: string): Change => ({ path: `${WS}/out/m.txt`, kind: { type: "update", move_path: to }, diff: "" });
    // 16 adds and a move: 18 targets.
    expect(await explain(source([ssh()]), patch([...files(16), move(KEY)], true))).toMatchObject({ decision: "deny", reason: "rule", rule: "ssh", command: `tool:apply_patch(${KEY})` });
    // A move inside the workspace meets no rule, and harness.ask is never lifted past the cap.
    const all = named([...files(16), `${WS}/out/m.txt`, `${WS}/out/n.txt`]);
    expect(await explain(source([ssh()], all), patch([...files(16), move(`${WS}/out/n.txt`)], true))).toMatchObject({ decision: "ask", reason: "harness", rule: "harness.ask", remember: false });
  });

  test("at TARGETS_HARD_MAX targets the paths are matched; one past it fails closed", async () => {
    expect(TARGETS_HARD_MAX).toBe(1024);
    // The bound counts targets, not distinct paths: one path named 1024 times is one probe, so the
    // probes' shared wait (`path-probe.ts`; 1024 distinct paths can miss it under load) never decides here.
    const same = (n: number) => Array.from({ length: n }, () => `${WS}/out/p0.txt`);
    expect(await explain(source([ssh()]), patch(same(TARGETS_HARD_MAX)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    const past = await explain(source([ssh()]), patch(same(TARGETS_HARD_MAX + 1)));
    expect(past).toMatchObject({ decision: "deny", reason: "rule", rule: "ssh" });
    expect(past.command?.startsWith("tool:apply_patch(")).toBe(true);
    expect(past.command).not.toBe(`tool:apply_patch(${WS}/out/p0.txt)`);
  });
});

describe("an oversized input: rules naming its tool decide by name, its family spellings by its paths (#289)", () => {
  // One workspace file whose diff passes TOOL_TEXT_MAX.
  const big = () => patch([add(`${WS}/out/a.txt`, "x".repeat(TOOL_TEXT_MAX))]);

  test("tool:apply_patch(…) is matched by the tool's name (a stated limit: its argument may match the diffs)", async () => {
    const marker = () => rule("marker", "deny", "tool:apply_patch(*review-marker*)");
    // Under 1 MiB the rule matches the patch's text, diffs included.
    expect(await explain(source([marker()]), patch([add(`${WS}/out/a.txt`, "+ review-marker")]))).toMatchObject({ decision: "deny", rule: "marker" });
    // Over it, any rule naming the tool decides by that name: it fails closed.
    expect(await explain(source([marker()]), big())).toMatchObject({ decision: "deny", reason: "rule", rule: "marker" });
    expect(await explain(source([rule("ssh", "deny", "tool:apply_patch(~/.ssh/**)")]), big())).toMatchObject({ decision: "deny", reason: "rule", rule: "ssh" });
  });

  test("tool:Write(…), the family spelling: an unrelated rule leaves the size ask, a matching one decides", async () => {
    expect(await explain(source([rule("ssh", "deny", "tool:Write(~/.ssh/**)")]), big())).toMatchObject({ decision: "ask", reason: "size", rule: "tool.oversized" });
    expect(await explain(source([rule("out", "deny", `tool:Write(${WS}/out/*)`)]), big())).toMatchObject({ decision: "deny", reason: "rule", rule: "out", command: `tool:apply_patch(${WS}/out/a.txt)` });
    // An ask: the matching one asks, never lifted; the unrelated one leaves the size ask.
    expect(await explain(source([rule("out", "ask", `tool:Write(${WS}/out/*)`)], named([`${WS}/out/a.txt`])), big())).toMatchObject({ decision: "ask", reason: "rule", rule: "out", remember: false });
    expect(await explain(source([rule("ssh", "ask", "tool:Write(~/.ssh/**)")]), big())).toMatchObject({ decision: "ask", reason: "size", rule: "tool.oversized" });
  });

  test("an oversized Glob is decided by its own rules' name too", async () => {
    const glob: ProviderRequest = { tool: "Glob", input: { pattern: `**/*.key${"x".repeat(TOOL_TEXT_MAX)}` } };
    expect(await explain(source([rule("key", "deny", "tool:Glob(**/*.key*)")]), glob)).toMatchObject({ decision: "deny", reason: "rule", rule: "key" });
    // An unrelated read-family path rule is matched by the search's root (the workspace): the size ask stands.
    expect(await explain(source([rule("else", "deny", "tool:Read(/v/elsewhere/*)")]), glob)).toMatchObject({ decision: "ask", reason: "size", rule: "tool.oversized" });
  });

  test("an oversized Grep keeps the text fallback for its own rules, which may match the query", async () => {
    // The query passes TOOL_TEXT_MAX; the search is rooted at the workspace.
    const grep = (query: string): ProviderRequest => ({ tool: "Grep", input: { pattern: query } });
    const big = grep(`release notes/archive ${"x".repeat(TOOL_TEXT_MAX)}`);
    const archive = () => rule("archive", "deny", "tool:Grep(release notes/archive*)");
    // Under 1 MiB it matches the query's text; over it, the tool-name fallback denies it.
    expect(await explain(source([archive()]), grep("release notes/archive 2026"))).toMatchObject({ decision: "deny", rule: "archive" });
    expect(await explain(source([archive()]), big)).toMatchObject({ decision: "deny", reason: "rule", rule: "archive" });
    // An unrelated read-family path rule is matched by the search's root: the size ask stands.
    expect(await explain(source([rule("else", "deny", "tool:Read(/v/elsewhere/*)")]), big)).toMatchObject({ decision: "ask", reason: "size", rule: "tool.oversized" });
  });

  test("a bare rule naming the tool still decides an oversized input by its name", async () => {
    expect(await explain(source([rule("bare", "deny", "tool:apply_patch")]), big())).toMatchObject({ decision: "deny", rule: "bare" });
  });
});

describe("a rule whose folder never answered holds for every request (#289 review)", () => {
  const alias = (effect: Rule["effect"]) => rule("alias", effect, "tool:Write(/v/alias/*)");

  test("deny: a capped patch naming a file under the real folder is denied, under finalAsk too", async () => {
    for (const finalAsk of [false, true]) {
      const env = fs(true);
      expect(await explain(source([alias("deny")]), patch([...files(16), "/v/dir/x.txt"], finalAsk), env), String(finalAsk)).toMatchObject({ decision: "deny", reason: "rule", rule: "alias" });
      // Uncertain: a workspace-only write meets it too, capped or not.
      expect(await explain(source([alias("deny")]), patch(files(17), finalAsk), env)).toMatchObject({ decision: "deny", rule: "alias" });
      expect(await explain(source([alias("deny")]), { tool: "Write", input: { file_path: `${WS}/out/a.txt`, content: "x" } }, env)).toMatchObject({ decision: "deny", rule: "alias" });
    }
    // Answered, the same folder denies only what is under it.
    expect(await explain(source([alias("deny")]), patch(files(17)), fs())).toMatchObject({ decision: "allow" });
    expect(await explain(source([alias("deny")]), patch([...files(16), "/v/dir/x.txt"]), fs())).toMatchObject({ decision: "deny", rule: "alias" });
  });

  test("ask: it asks, and no remembered allow lifts it", async () => {
    const req = { tool: "Write", input: { file_path: "/v/dir/x.txt", content: "x" } };
    const remembered = ["tool:Write(/v/dir/x.txt)"];
    expect(await explain(source([alias("ask")], remembered), req, fs(true))).toMatchObject({ decision: "ask", reason: "rule", rule: "alias", command: "tool:Write(/v/dir/x.txt)", remember: false });
    // Answered, the remembered allow lifts it.
    expect(await explain(source([alias("ask")], remembered), req, fs())).toMatchObject({ decision: "allow" });
  });

  test("recovery on the same file system: the answer clears the blanket hold; a timed-out refresh keeps the previous answer", async () => {
    const { env, lookups, release, hang, retarget } = fsCtl();
    const rules = () => source([alias("deny")]);
    const dir = patch([...files(16), "/v/dir/x.txt"]);
    const other = patch([...files(16), "/v/other/y.txt"]);
    // Never answered: every request meets the rule.
    expect(await explain(rules(), patch(files(17)), env)).toMatchObject({ decision: "deny", rule: "alias" });
    expect(lookups.alias).toBe(1);
    // The original lookup answers: the next request is matched by the folder's real path.
    release();
    await flush();
    expect(await explain(rules(), patch(files(17)), env)).toMatchObject({ decision: "allow" });
    expect(await explain(rules(), dir, env)).toMatchObject({ decision: "deny", rule: "alias" });
    expect(await explain(rules(), other, env)).toMatchObject({ decision: "allow" });
    // Within the TTL nothing is looked up again.
    expect(lookups.alias).toBe(1);
    // Past it the link points elsewhere and the refresh hangs: the previous answer stands meanwhile.
    hang();
    retarget("/v/other");
    const real = Date.now.bind(Date);
    const spy = vi.spyOn(Date, "now").mockImplementation(() => real() + RESOLVE_TTL_MS);
    try {
      expect(await explain(rules(), patch(files(17)), env)).toMatchObject({ decision: "allow" });
      expect(lookups.alias).toBe(2);
      expect(await explain(rules(), dir, env)).toMatchObject({ decision: "deny", rule: "alias" });
      expect(await explain(rules(), other, env)).toMatchObject({ decision: "allow" });
      // One refresh at a time.
      expect(lookups.alias).toBe(2);
      // The refresh answers: the verdict follows the new target.
      release();
      await flush();
      expect(await explain(rules(), dir, env)).toMatchObject({ decision: "allow" });
      expect(await explain(rules(), other, env)).toMatchObject({ decision: "deny", rule: "alias" });
      expect(await explain(rules(), patch(files(17)), env)).toMatchObject({ decision: "allow" });
    } finally {
      spy.mockRestore();
    }
  });
});

describe("what a decision reports late, and what stays a deny (#589 review I1, I2)", () => {
  const read = (file_path: string): ProviderRequest => ({ tool: "Read", input: { file_path } });

  test("a rule folder that never answers: its deny is held, reported late with the rule and folder", async () => {
    const x = await explain(source([rule("alias", "deny", "tool:Read(/v/alias/*)")]), read(`${WS}/out/a.txt`), fs(true));
    expect(x).toMatchObject({ decision: "deny", rule: "alias", late: { what: "ruleFolder", rule: "alias", folder: "/v/alias/" } });
  });

  test("a deny that matched wins over one held for a late folder, and is never reported late", async () => {
    const rules = [rule("alias", "deny", "tool:Read(/v/alias/*)"), rule("keys", "deny", "tool:Read(*.key)")];
    const x = await explain(source(rules), read(`${WS}/out/a.key`), fs(true));
    expect(x).toMatchObject({ decision: "deny", rule: "keys" });
    expect(x).not.toHaveProperty("late");
    // A text rule's deny waits on nothing either.
    const text = await explain(source([rule("alias", "deny", "tool:Read(/v/alias/*)"), rule("exact", "deny", `tool:Read(${WS}/out/a.txt)`)]), read(`${WS}/out/a.txt`), fs(true));
    expect(text).toMatchObject({ decision: "deny", rule: "exact" });
    expect(text).not.toHaveProperty("late");
  });

  test("bind: the decision takes the target's real path as spelled (no identity on a virtual file system)", async () => {
    const x = await explain(source([rule("keys", "deny", "tool:Read(*.key)")]), { ...read(`${WS}/out/a.txt`), bind: true });
    expect(x).toMatchObject({ decision: "allow", opened: [{ path: `${WS}/out/a.txt` }] });
    expect(await explain(source([rule("keys", "deny", "tool:Read(*.key)")]), read(`${WS}/out/a.txt`))).not.toHaveProperty("opened");
  });
});
