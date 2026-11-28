// The Claude Code adapter's documented residuals (spec §8.6.4, owner 2026-11-16 "ship"): a list
// that only warns, on the `agent.providers` line and at a session's start, and never turns the
// adapter off; and the helper that parks a must-deny probe as a residual. Lists are injected:
// the shipped `CLAUDE_CODE_RESIDUALS` is never edited by a test.
import { describe, expect, test } from "vitest";
import { instanceSandbox, unconfinedBash } from "../src/agent/claude/bash-sandbox.ts";
import { CLAUDE_CODE_RESIDUALS, type ClaudeCodeResidual, instanceResiduals, RESIDUALS_WARNING, residualsOffFix, residualsWarning, residualStartWarnings, UNCONFINED_BASH_RESIDUAL } from "../src/agent/claude/residuals.ts";
import { pendingMustDeny } from "./support/residual.ts";

const R1: ClaudeCodeResidual = { id: "codexo-17-A1", class: "A", summary: "a probe the sandbox still lets through", spec: "§8.6.4" };
const R2: ClaudeCodeResidual = { id: "codexo-17-C2", class: "C", summary: "a second one\nwith a second line", spec: "§28.7" };

describe("the residuals list", () => {
  test("shipped_list_is_well_formed", () => {
    // Whatever the orchestrator fills in: ids unique, a class A or C, a summary and a spec reference.
    const ids = CLAUDE_CODE_RESIDUALS.map((r) => r.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const r of CLAUDE_CODE_RESIDUALS) {
      expect(r.id, r.id).toMatch(/^\S+$/);
      expect(["A", "C"], r.id).toContain(r.class);
      expect(r.summary.trim(), r.id).not.toBe("");
      expect(r.spec.trim(), r.id).not.toBe("");
    }
  });

  test("auto_mode_and_bash_residuals_are_listed (7D Task 20 item 11)", () => {
    // The owner's accepted trade-offs, each named: classifier allows bypass Finisher's checks,
    // `Bash` shares the CLI's grant on its home, the rc's exports reach commands, and `Bash`
    // runs unconfined unless an instance proves its sandbox (review S3).
    expect(CLAUDE_CODE_RESIDUALS.map((r) => [r.id, r.class])).toEqual([
      ["am-d2a-classifier", "A"],
      ["am-q1b-bash-home", "A"],
      ["am-qa-rc-exports", "A"],
      ["am-189-extensions", "A"],
      ["am-qb-bash-unconfined", "A"],
    ]);
    const text = CLAUDE_CODE_RESIDUALS.map((r) => r.summary).join(" | ");
    expect(text).toMatch(/classifier-approved calls bypass Finisher's checks/);
    expect(text).toMatch(/your shell rc's exports reach agent commands/);
    // Nowhere does a residual claim the guard covers an auto-approved call or `Bash`.
    expect(text).not.toMatch(/guard (covers|holds for)/);
  });

  test("the home residual says Bash can write the Claude home, and that it persists (review S4)", () => {
    const home = CLAUDE_CODE_RESIDUALS.find((r) => r.id === "am-q1b-bash-home")!.summary;
    expect(home).toMatch(/read .*sign-in token/);
    expect(home).toMatch(/write/);
    expect(home).toMatch(/~\/\.claude\/settings\.json/);
    expect(home).toMatch(/hooks/);
    expect(home).toMatch(/permissions\.allow/);
    expect(home).toMatch(/MCP servers in ~\/\.claude\.json/);
    expect(home).toMatch(/plain CLI and later sessions/);
  });

  test("the session-start and providers warnings name the unconfined-Bash residual (review S3)", () => {
    const log: string[] = [];
    const [w] = residualStartWarnings(CLAUDE_CODE_RESIDUALS, (m) => void log.push(m))("claudeCode");
    expect(w!.message).toContain("am-qb-bash-unconfined (class A): Bash runs unconfined");
    expect(residualsWarning(instanceResiduals(true))!.message).toContain("am-qb-bash-unconfined");
    // Proven on (an instance whose sandbox is on): every other residual stays, this one goes.
    expect(instanceResiduals(false).map((r) => r.id)).toEqual(["am-d2a-classifier", "am-q1b-bash-home", "am-qa-rc-exports", "am-189-extensions"]);
  });

  test("the read residuals name what stays open (#189): MCP servers and hooks; Bash until its canary is refused", () => {
    const ext = CLAUDE_CODE_RESIDUALS.find((r) => r.id === "am-189-extensions")!.summary;
    expect(ext).toMatch(/MCP servers and hooks/);
    expect(ext).toMatch(/local\.key/);
    expect(ext).toMatch(/~\/\.ssh/);
    expect(CLAUDE_CODE_RESIDUALS.find((r) => r.id === "am-qb-bash-unconfined")!.summary).toMatch(/canary read/);
  });

  test("unconfined_bash_residual_only_when_the_sandbox_is_not_on", () => {
    const on = instanceSandbox({ setting: true, os: "linux", underProfile: false, probe: { enabled: true, proof: "pass", canary: true }, finServer: "/x.sock" });
    expect(on.state).toBe("on");
    expect(instanceResiduals(unconfinedBash(on)).map((r) => r.id)).not.toContain(UNCONFINED_BASH_RESIDUAL.id);
    for (const sb of [
      instanceSandbox({ setting: false, os: "linux", underProfile: false }),
      instanceSandbox({ setting: true, os: "win32", underProfile: false }),
      instanceSandbox({ setting: true, os: "linux", underProfile: false, probe: { enabled: true } }),
    ]) {
      expect(instanceResiduals(unconfinedBash(sb)).at(-1)).toEqual(UNCONFINED_BASH_RESIDUAL);
    }
    expect(UNCONFINED_BASH_RESIDUAL.summary).toMatch(/^Bash runs unconfined/);
  });

  test("empty_list_warns_nothing", () => {
    expect(residualsWarning([])).toBeUndefined();
    expect(residualsOffFix([])).toBe("set agents.claudeCode.enabled to true in settings.json");
    const log: string[] = [];
    expect(residualStartWarnings([], (m) => void log.push(m))("claudeCode")).toEqual([]);
    expect(log).toEqual([]);
  });

  test("non_empty_list_warns_each_residual_on_one_line", () => {
    const w = residualsWarning([R1, R2])!;
    expect(w.code).toBe(RESIDUALS_WARNING);
    for (const r of [R1, R2]) expect(w.message).toContain(`${r.id} (class ${r.class})`);
    expect(w.message).toContain("a probe the sandbox still lets through");
    // One line per residual: a summary's own line break never reaches the message.
    expect(w.message).not.toContain("\n");
    expect(w.message).toContain("a second one with a second line");
    expect(w.details).toEqual({
      harness: "claudeCode",
      residuals: [
        { id: R1.id, class: "A", summary: R1.summary, spec: "§8.6.4" },
        { id: R2.id, class: "C", summary: "a second one with a second line", spec: "§28.7" },
      ],
    });
    expect(w.fix).toMatch(/agents\.claudeCode\.enabled to false/);
    // Off: the fix says how to turn it on and what that brings.
    const fix = residualsOffFix([R1, R2]);
    expect(fix).toMatch(/^set agents\.claudeCode\.enabled to true in settings\.json/);
    expect(fix).toContain("codexo-17-A1 (class A)");
    expect(fix).toContain("codexo-17-C2 (class C)");
  });

  test("session_start_notice_once_and_on_claude_code_only", () => {
    const log: string[] = [];
    const warn = residualStartWarnings([R1], (m) => void log.push(m));
    expect(warn("builtin")).toEqual([]);
    expect(warn("codex")).toEqual([]);
    expect(log).toEqual([]);
    expect(warn("claudeCode")).toEqual([residualsWarning([R1])]);
    expect(warn("claudeCode")).toEqual([residualsWarning([R1])]);
    // The log line is written once per server; the answer carries the warning every time.
    expect(log).toHaveLength(1);
    expect(log[0]).toContain("codexo-17-A1 (class A)");
  });
});

describe("pending must-deny probes", () => {
  test("an_unlisted_id_is_refused", () => {
    expect(() => pendingMustDeny("codexo-17-A9", "nothing parked", undefined, { residuals: [R1] })).toThrow(/not in CLAUDE_CODE_RESIDUALS/);
  });

  // The two forms the orchestrator uses (injected list): a todo, and an expected failure that
  // passes while the probe still fails and fails once the probe is fixed.
  pendingMustDeny("codexo-17-A1", "a todo probe", undefined, { residuals: [R1] });
  pendingMustDeny(
    "codexo-17-C2",
    "an expected-fail probe",
    () => {
      throw new Error("still let through");
    },
    { residuals: [R2] },
  );
});
