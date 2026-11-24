// The user's own Codex exec-policy `allow` rules (Gitea #290; owner decision 2026-11-23):
// `detectAllowRules` over temp folders, and the adapter over `fake-codex` refusing a manual-mode
// instance while such a rule exists and noticing it once in auto mode. The file reader's own
// cases (the whitelist, the differential run against the pinned Codex) are in
// `agent-codex-exec-rules-parse.test.ts`.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ProviderEvent } from "@finisher/contracts";
import { Cause, Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { detectAllowRules, EXEC_POLICY_FIX, MAX_FILES, MAX_TOTAL_BYTES, ruleDirsOf, systemCodexDirs } from "../src/agent/codex/exec-rules.ts";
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
const STRAY_SYSTEM = systemCodexDirs().map((d) => join(d, "rules")).find((d) => existsSync(d));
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
  return { home, workspace, detect: (...systems: string[]) => detectAllowRules(home, [workspace], { systems }) };
};

describe("detectAllowRules", () => {
  scanned("rule_without_decision_counts_as_allow", async () => {
    const l = layout();
    plant(join(l.home, "rules"), "default.rules", 'prefix_rule(pattern=["ls"])\nprefix_rule(\n  pattern=["cat"],\n  # decision="prompt"\n  justification="read",\n)\n');
    expect(await l.detect()).toEqual({ files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 2 }], total: 2 });
  });

  scanned("prompt_and_forbidden_rules_are_not_allows", async () => {
    const l = layout();
    plant(join(l.home, "rules"), "a.rules", 'prefix_rule(pattern=["rm"], decision="forbidden")\nprefix_rule(pattern=["git", "push"], decision = \'prompt\')\n# prefix_rule(pattern=["x"])\n');
    plant(join(l.home, "rules"), "notes.txt", ALLOW);
    expect(await l.detect()).toEqual({ files: [], total: 0 });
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
    expect(await detectAllowRules(home, [workspace], { systems: [] })).toEqual({ files: [{ path: join("rules", "default.rules"), in: "codexHome", count: 1 }], total: 1 });
  });

  scanned("no_rules_opens_normally (detection): no rules folder, an empty one", async () => {
    const l = layout();
    expect(await l.detect()).toEqual({ files: [], total: 0 });
    mkdirSync(join(l.home, "rules"));
    expect(await l.detect()).toEqual({ files: [], total: 0 });
  });
});

describe("detectAllowRules: links, the system layer, both workspaces, an unreadable ancestor (reviews of 75df2b865, 2dac34d0d)", () => {
  scanned("given_and_resolved_workspaces_scanned_once: Codex's cwd as given and as resolved, each folder once", async () => {
    if (WIN) return;
    const l = layout();
    // `G/ws` links to the resolved workspace: Codex's cwd as given walks `G`, the resolved one `P`.
    mkdirSync(join(ctx.tmp, "G"));
    symlinkSync(l.workspace, join(ctx.tmp, "G", "ws"));
    // `L` links to `P`: its `.codex` is `P/.codex`, read once.
    symlinkSync(join(ctx.tmp, "P"), join(ctx.tmp, "L"));
    plant(join(ctx.tmp, "G", ".codex", "rules"), "g.rules", ALLOW);
    plant(join(ctx.tmp, "P", ".codex", "rules"), "p.rules", ALLOW);
    const r = await detectAllowRules(l.home, [join(ctx.tmp, "G", "ws"), join(ctx.tmp, "L", "workspace", "S"), l.workspace, l.workspace], { systems: [] });
    expect(r.files).toEqual([
      { path: join("..", ".codex", "rules", "g.rules"), in: "workspace", count: 1 },
      { path: join("..", "..", ".codex", "rules", "p.rules"), in: "workspace", count: 1 },
    ]);
    expect(r.total).toBe(2);
  });

  test("system_codex_dirs: /etc/codex off Windows; on it %ProgramData% and Codex's fallback C:\\ProgramData", () => {
    expect(systemCodexDirs("linux", {})).toEqual(["/etc/codex"]);
    expect(systemCodexDirs("darwin", {})).toEqual(["/etc/codex"]);
    expect(systemCodexDirs("win32", { ProgramData: "C:\\ProgramData" })).toEqual(["C:\\ProgramData\\OpenAI\\Codex"]);
    expect(systemCodexDirs("win32", { ProgramData: "D:\\Data" })).toEqual(["D:\\Data\\OpenAI\\Codex", "C:\\ProgramData\\OpenAI\\Codex"]);
    // Unset: never skipped (the review of f83666400's one fail-open).
    expect(systemCodexDirs("win32", {})).toEqual(["C:\\ProgramData\\OpenAI\\Codex"]);
  });

  scanned("scan_caps_fail_closed: past MAX_FILES entries the rest count as one allow", async () => {
    const l = layout();
    const rules = join(l.home, "rules");
    for (let i = 0; i < MAX_FILES + 5; i++) plant(rules, `r${String(i).padStart(3, "0")}.rules`, 'prefix_rule(pattern=["rm"], decision="forbidden")\n');
    const r = await l.detect();
    expect(r).toEqual({ files: [{ path: join("rules", `r${String(MAX_FILES).padStart(3, "0")}.rules`), in: "codexHome", count: 1, failed: "limit" }], total: 1 });
  });

  scanned("scan_caps_fail_closed: past MAX_TOTAL_BYTES the rest count as one allow", async () => {
    const l = layout();
    const rules = join(l.home, "rules");
    const line = 'prefix_rule(pattern=["rm"], decision="forbidden")\n';
    const big = line.repeat(Math.floor((MAX_TOTAL_BYTES / 4 - 1024) / line.length));
    for (const n of ["a", "b", "c", "d", "e"]) plant(rules, `${n}.rules`, big);
    const r = await l.detect();
    expect(r).toEqual({ files: [{ path: join("rules", "e.rules"), in: "codexHome", count: 1, failed: "limit" }], total: 1 });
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
    // `failure` is parsed from the message by a pattern that cannot take the nested `files`; `error` is the failure itself.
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
