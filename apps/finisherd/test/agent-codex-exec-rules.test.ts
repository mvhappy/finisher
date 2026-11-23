// The user's own Codex exec-policy `allow` rules (Gitea #290; owner decision 2026-11-23):
// `detectAllowRules` over temp folders, and the adapter over `fake-codex` refusing a manual-mode
// instance while such a rule exists and noticing it once in auto mode.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ProviderEvent } from "@finisher/contracts";
import { Cause, Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { countAllows, detectAllowRules, EXEC_POLICY_FIX, ruleDirsOf, systemCodexDir } from "../src/agent/codex/exec-rules.ts";
import { setSandboxStatusSource } from "../src/sandbox/status.ts";
import { type Ctx, codexHomeOf, openWatched, runEffect as run, typed, until, waitFor } from "./support/codex-session.ts";
import { FAKE_CODEX } from "./support/fake-codex.ts";

const WIN = process.platform === "win32";
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";

// The scan walks every folder above the workspace, and the adapter's also reads the system layer:
// a `.codex/rules` above the test's temp folder, or `/etc/codex/rules`, would be counted, so the
// cases that would see it are skipped with the folder named (outside the test tree, not ours).
const strayAbove = (): string | undefined => ruleDirsOf(realpathSync(tmpdir())).map((d) => join(d, ".codex", "rules")).find((d) => existsSync(d));
const STRAY = strayAbove();
const SYSTEM = systemCodexDir();
const STRAY_SYSTEM = SYSTEM === null || !existsSync(join(SYSTEM, "rules")) ? undefined : join(SYSTEM, "rules");
for (const d of [STRAY, STRAY_SYSTEM]) if (d !== undefined) console.warn(`agent-codex-exec-rules: skipping the cases that would count ${d}`);
const scanned = test.skipIf(STRAY !== undefined);
const withFake = test.skipIf(WIN || (!existsSync(FAKE_CODEX) && !REQUIRE) || STRAY !== undefined || STRAY_SYSTEM !== undefined);

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

const ctx: Ctx = { tmp: "", server: undefined, restore: undefined, cleanups: [] };
beforeEach(() => {
  ctx.tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-exec-rules-")));
});
afterEach(async () => {
  for (const c of ctx.cleanups.splice(0).reverse()) await c();
  if (ctx.restore !== undefined) setSandboxStatusSource(ctx.restore);
  ctx.restore = undefined;
  invalidateCodexDetection();
  rmSync(ctx.tmp, { recursive: true, force: true });
});

const ALLOW = 'prefix_rule(pattern = ["git", "push"], decision = "allow")\n';
const plant = (dir: string, name: string, text: string) => {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, name), text);
};
/** A Codex home and a workspace under the test's temp folder (the workspace has no `.git` above it). */
const layout = () => {
  const home = join(ctx.tmp, "home", ".codex");
  const workspace = join(ctx.tmp, "P", "workspace", "S");
  mkdirSync(home, { recursive: true });
  mkdirSync(workspace, { recursive: true });
  return { home, workspace, detect: (system: string | null = null) => detectAllowRules(home, ruleDirsOf(workspace), { system }) };
};

describe("detectAllowRules", () => {
  scanned("rule_without_decision_counts_as_allow", async () => {
    const l = layout();
    plant(join(l.home, "rules"), "default.rules", 'prefix_rule(pattern=["ls"])\nprefix_rule(\n  pattern=["cat"],\n  # decision="prompt"\n  justification="read",\n)\n');
    expect(await l.detect()).toEqual({ files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 2 }], total: 2 });
    // An explicit allow, a non-literal decision and a splat are allows too.
    expect(countAllows(ALLOW)).toBe(1);
    expect(countAllows('d = "prompt"\nprefix_rule(pattern=["ls"], decision=d)\n')).toBe(1);
    expect(countAllows('prefix_rule(**{"pattern": ["ls"], "decision": "prompt"})\n')).toBe(1);
    // A decision named twice is not read as the safe one.
    expect(countAllows('prefix_rule(pattern=["ls"], decision="prompt", decision="allow")\n')).toBe(1);
    // A literal inside another argument is not the call's decision.
    expect(countAllows(`prefix_rule(pattern=["ls"], justification='decision="prompt"')\n`)).toBe(1);
  });

  scanned("prompt_and_forbidden_rules_are_not_allows", async () => {
    const l = layout();
    plant(join(l.home, "rules"), "a.rules", 'prefix_rule(pattern=["rm"], decision="forbidden")\nprefix_rule(pattern=["git", "push"], decision = \'prompt\')\n# prefix_rule(pattern=["x"])\ns = "prefix_rule(x)"\n');
    plant(join(l.home, "rules"), "notes.txt", ALLOW);
    expect(await l.detect()).toEqual({ files: [], total: 0 });
    expect(countAllows('prefix_rule(pattern=["a"], decision="forbidden", justification="""a ) "quoted" (""")\n')).toBe(0);
  });

  scanned("unparseable_rules_file_fails_closed", async () => {
    const l = layout();
    const rules = join(l.home, "rules");
    plant(rules, "a.rules", 'prefix_rule(pattern=["ls"], decision="prompt"\n');
    plant(rules, "b.rules", 'p = prefix_rule\np(pattern=["ls"], decision="prompt")\n');
    plant(rules, "c.rules", 'load("other.rules", "x")\n');
    plant(rules, "d.rules", 'prefix_rule(pattern=["ls], decision="prompt")\n');
    mkdirSync(join(rules, "e.rules"));
    const r = await l.detect();
    expect(r.files.map((f) => [f.path, f.count, f.failed])).toEqual([
      [join("rules", "a.rules"), 1, "unparseable"],
      [join("rules", "b.rules"), 1, "unparseable"],
      [join("rules", "c.rules"), 1, "unparseable"],
      [join("rules", "d.rules"), 1, "unparseable"],
      [join("rules", "e.rules"), 1, "unreadable"],
    ]);
    expect(r.total).toBe(5);
    if (!WIN && process.getuid?.() !== 0) {
      chmodSync(rules, 0o000);
      try {
        expect(await l.detect()).toEqual({ files: [{ path: "rules", in: "codexHome", count: 1, failed: "unreadable" }], total: 1 });
      } finally {
        chmodSync(rules, 0o700);
      }
    }
  });

  scanned("workspace_codex_rules_detected: the workspace's and its ancestors' .codex/rules, relative to the workspace", async () => {
    const l = layout();
    plant(join(l.workspace, ".codex", "rules"), "w.rules", ALLOW);
    plant(join(ctx.tmp, "P", ".codex", "rules"), "p.rules", ALLOW + ALLOW);
    const r = await l.detect();
    expect(r.files).toEqual([
      { path: join(".codex", "rules", "w.rules"), in: "workspace", count: 1 },
      { path: join("..", "..", ".codex", "rules", "p.rules"), in: "workspace", count: 2 },
    ]);
    expect(r.total).toBe(3);
    expect(JSON.stringify(r)).not.toContain(ctx.tmp);
  });

  scanned("the Codex home is read once when it is an ancestor's .codex", async () => {
    const home = join(ctx.tmp, ".codex");
    const workspace = join(ctx.tmp, "P", "workspace", "S");
    mkdirSync(workspace, { recursive: true });
    plant(join(home, "rules"), "default.rules", ALLOW);
    expect(await detectAllowRules(home, ruleDirsOf(workspace), { system: null })).toEqual({ files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 1 }], total: 1 });
  });

  scanned("no_rules_opens_normally (detection): no rules folder, an empty one", async () => {
    const l = layout();
    expect(await l.detect()).toEqual({ files: [], total: 0 });
    mkdirSync(join(l.home, "rules"));
    expect(await l.detect()).toEqual({ files: [], total: 0 });
  });
});

describe("detectAllowRules: nesting, links, the system layer, an unreadable ancestor (review of 75df2b865)", () => {
  test("nested_prefix_rule_calls_count: a call inside another's arguments is an allow, and so is its holder", () => {
    expect(countAllows('prefix_rule(pattern=["ls"], decision="prompt", justification=str(prefix_rule(pattern=["rm"])))\n')).toBe(2);
    expect(countAllows('prefix_rule(pattern=["ls"] + ([] if prefix_rule(pattern=["rm"]) else []), decision="prompt")\n')).toBe(2);
    // A decided call holding a decided one is still an allow (fail closed); the inner one is not.
    expect(countAllows('prefix_rule(pattern=["ls"], decision="prompt", justification=str(prefix_rule(pattern=["rm"], decision="forbidden")))\n')).toBe(1);
    // A mention in a string is no call.
    expect(countAllows('prefix_rule(pattern=["ls"], decision="prompt", justification="see prefix_rule(x)")\n')).toBe(0);
  });

  scanned("linked_or_special_rules_entry_fails_closed: a link (to auth.json) and a folder count one allow each, unread", async () => {
    const l = layout();
    const rules = join(l.home, "rules");
    mkdirSync(rules, { recursive: true });
    writeFileSync(join(l.home, "auth.json"), ALLOW);
    if (!WIN) symlinkSync(join(l.home, "auth.json"), join(rules, "a.rules"));
    mkdirSync(join(rules, "b.rules"));
    const r = await l.detect();
    expect(r.files).toEqual([
      ...(WIN ? [] : [{ path: join("rules", "a.rules"), in: "codexHome", count: 1, failed: "unreadable" }]),
      { path: join("rules", "b.rules"), in: "codexHome", count: 1, failed: "unreadable" },
    ]);
  });

  scanned("system_layer_rules_detected: shown as system:<name>, never its absolute path", async () => {
    const l = layout();
    const system = join(ctx.tmp, "etc", "codex");
    plant(join(system, "rules"), "site.rules", ALLOW);
    plant(join(system, "rules"), "safe.rules", 'prefix_rule(pattern=["rm"], decision="forbidden")\n');
    const r = await l.detect(system);
    expect(r).toEqual({ files: [{ path: "system:site.rules", in: "system", count: 1 }], total: 1 });
    expect(JSON.stringify(r)).not.toContain(ctx.tmp);
  });

  scanned("unreadable_workspace_ancestor_rules_fail_closed: EACCES on a project folder's .codex/rules", async () => {
    if (WIN || process.getuid?.() === 0) return;
    const l = layout();
    const rules = join(ctx.tmp, "P", ".codex", "rules");
    plant(rules, "p.rules", 'prefix_rule(pattern=["rm"], decision="forbidden")\n');
    chmodSync(rules, 0o000);
    try {
      expect(await l.detect()).toEqual({ files: [{ path: join("..", "..", ".codex", "rules"), in: "workspace", count: 1, failed: "unreadable" }], total: 1 });
    } finally {
      chmodSync(rules, 0o700);
    }
  });
});

describe("a Codex instance with the user's exec-policy allows (owner, 2026-11-23)", () => {
  const named = (events: ProviderEvent[], n: string) => events.filter((e) => e.type === "notice" && e.name === n);
  const homeRules = () => join(codexHomeOf(ctx), "rules");

  withFake("manual_refused_with_user_allow_rule: PROVIDER_UNAVAILABLE {execPolicyAllow, files}, nothing spawned", async () => {
    plant(homeRules(), "default.rules", ALLOW);
    const failed = await openWatched(ctx, {}, { guardian: false, mayFail: true });
    expect(failed.failure?.code).toBe("PROVIDER_UNAVAILABLE");
    expect(failed.error).toMatchObject({
      code: "PROVIDER_UNAVAILABLE",
      details: { harness: "codex", reason: "execPolicyAllow", count: 1, files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 1 }] },
      fix: EXEC_POLICY_FIX,
    });
    expect(failed.spawns).toEqual([]);
  });

  withFake("workspace_codex_rules_detected: a project folder's .codex/rules refuses a manual instance", async () => {
    plant(join(ctx.tmp, "P", ".codex", "rules"), "p.rules", ALLOW);
    const failed = await openWatched(ctx, {}, { guardian: false, mayFail: true });
    expect(failed.error).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "execPolicyAllow", files: [{ path: join("..", "..", ".codex", "rules", "p.rules"), in: "workspace", count: 1 }] } });
    expect(JSON.stringify(failed.error)).not.toContain(ctx.tmp);
    expect(failed.spawns).toEqual([]);
  });

  withFake("auto_notices_user_allow_rule_once: one notice across the instance's processes", async () => {
    plant(homeRules(), "default.rules", ALLOW + 'prefix_rule(pattern=["ls"], decision="prompt")\n');
    const w = await openWatched(ctx, { turns: [{ steps: [{ say: "one" }] }, { steps: [{ say: "two" }] }] }, { guardian: true, idleCloseMs: 300 });
    await run(w.provider.startTurn({ runId: "r1", text: "first" }));
    await until(() => (w.spawns[0]?.exitedAt !== undefined ? true : undefined));
    await run(w.provider.startTurn({ runId: "r2", text: "second" }));
    await until(() => (w.events.filter((e) => e.type === "turnCompleted").length === 2 ? true : undefined));
    expect(w.spawns).toHaveLength(2);
    expect(named(w.events, "execPolicyAdvisory")).toEqual([
      {
        type: "notice",
        name: "execPolicyAdvisory",
        details: { harness: "codex", count: 1, files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 1 }], message: expect.stringContaining("exec-policy allow rules") },
      },
    ]);
  });

  withFake("no_rules_opens_normally: manual and auto open with no advisory", async () => {
    // A rules file with only prompt/forbidden rules is no allow either.
    plant(homeRules(), "default.rules", 'prefix_rule(pattern=["rm"], decision="forbidden")\n');
    for (const guardian of [false, true]) {
      const w = await openWatched(ctx, { turns: [{ steps: [{ say: "ok" }] }] }, { guardian });
      await run(w.provider.startTurn({ runId: "r1", text: "go" }));
      await waitFor(w, typed("turnCompleted"));
      expect(named(w.events, "execPolicyAdvisory")).toEqual([]);
      expect(w.spawns).toHaveLength(1);
      await w.close();
      rmSync(join(ctx.tmp, "data"), { recursive: true, force: true });
      rmSync(join(ctx.tmp, "P"), { recursive: true, force: true });
    }
  });

  withFake("rules_added_between_processes (manual): the respawn after an idle close is refused", async () => {
    const w = await openWatched(ctx, { turns: [{ steps: [{ say: "one" }] }, { steps: [{ say: "two" }] }] }, { guardian: false, idleCloseMs: 300 });
    await run(w.provider.startTurn({ runId: "r1", text: "first" }));
    await until(() => (w.spawns[0]?.exitedAt !== undefined ? true : undefined));
    plant(homeRules(), "default.rules", ALLOW);
    const second = await Effect.runPromiseExit(w.provider.startTurn({ runId: "r2", text: "second" }));
    expect(Exit.isFailure(second)).toBe(true);
    if (Exit.isFailure(second)) expect(Cause.squash(second.cause)).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "execPolicyAllow", count: 1 }, fix: EXEC_POLICY_FIX });
    expect(w.spawns).toHaveLength(1);
  });

  withFake("rules_added_between_processes (auto): the second process gives the advisory the first had none of", async () => {
    const w = await openWatched(ctx, { turns: [{ steps: [{ say: "one" }] }, { steps: [{ say: "two" }] }] }, { guardian: true, idleCloseMs: 300 });
    await run(w.provider.startTurn({ runId: "r1", text: "first" }));
    await until(() => (w.spawns[0]?.exitedAt !== undefined ? true : undefined));
    expect(named(w.events, "execPolicyAdvisory")).toEqual([]);
    plant(homeRules(), "default.rules", ALLOW);
    await run(w.provider.startTurn({ runId: "r2", text: "second" }));
    await until(() => (w.events.filter((e) => e.type === "turnCompleted").length === 2 ? true : undefined));
    expect(w.spawns).toHaveLength(2);
    expect(named(w.events, "execPolicyAdvisory")).toMatchObject([{ details: { harness: "codex", count: 1, files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 1 }] } }]);
  });
});
