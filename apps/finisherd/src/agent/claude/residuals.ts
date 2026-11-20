// The Claude Code adapter's documented residuals (spec §8.6.4, owner 2026-11-16 "ship"): the open
// findings it ships with, each a class A (credential exposure) or class C (self-lockout or
// availability) finding from a codex-o re-check that is not fixed yet.
//
// The list is **documentation and a warning only**; it never turns the adapter off
// (`agents.claudeCode.enabled` alone does, `settings.ts`). While it is non-empty and the adapter
// is on, the Claude Code line of `agent.providers` (`detect.ts`) and every `agent.session.start`
// answer on `claudeCode` (`residualStartWarnings`, wired in `wiring.ts`) carry the warning
// `claudeCodeResiduals`, naming each residual by id, class and one line; the server logs it once.
// Off, the line's fix names them. An empty list changes nothing.
//
// **Adding a residual** (the orchestrator, at landing): append `{id, class, summary, spec}` here,
// where `id` is the review's finding id (`codexo-17-A1`), `summary` one line, and `spec` the spec
// section that records it; record it in spec §8.6.4's ship paragraph too. Then keep the finding's
// must-deny probe as a pending one instead of deleting or skipping it:
//
//     import { pendingMustDeny } from "./support/residual.ts";
//     // was: test("probe name", async () => { ... });
//     pendingMustDeny("codexo-17-A1", "probe name", async () => { ... });  // expected to fail
//     pendingMustDeny("codexo-17-C1", "probe name");                       // a todo, no body yet
//
// With a body it runs as `test.fails`: green while the probe still fails, red once it passes, so
// the fix also removes the entry here and turns the probe back into a plain `test`. An id that is
// not in this list throws when the suite is collected. Removing the last entry ends the warning.
import type { AgentWarning, Harness } from "@finisher/contracts";

/** One open finding the adapter ships with. */
export interface ClaudeCodeResidual {
  /** The review's finding id (`codexo-17-A1`). */
  readonly id: string;
  /** A: credential exposure; C: self-lockout or availability. */
  readonly class: "A" | "C";
  /** What is still let through, in one line. */
  readonly summary: string;
  /** The spec section that records it (`§8.6.4`). */
  readonly spec: string;
}

/** The residuals Claude Code ships with: empty at landing (2026-11-17: no class A or C finding open, spec §8.6.4). */
export const CLAUDE_CODE_RESIDUALS: readonly ClaudeCodeResidual[] = [];

/** The warning's code on the providers line and the session-start answer. */
export const RESIDUALS_WARNING = "claudeCodeResiduals";

const oneLine = (s: string) => s.replace(/\s+/g, " ").trim();
const named = (list: readonly ClaudeCodeResidual[]) => list.map((r) => `${r.id} (class ${r.class}): ${oneLine(r.summary)}`).join("; ");

/** The residuals as one warning, or `undefined` for an empty list. */
export function residualsWarning(list: readonly ClaudeCodeResidual[] = CLAUDE_CODE_RESIDUALS): AgentWarning | undefined {
  if (list.length === 0) return undefined;
  const n = list.length === 1 ? "1 documented residual risk" : `${list.length} documented residual risks`;
  return {
    code: RESIDUALS_WARNING,
    message: `Claude Code runs with ${n}: ${named(list)}`,
    details: { harness: "claudeCode", residuals: list.map((r) => ({ id: r.id, class: r.class, summary: oneLine(r.summary), spec: r.spec })) },
    fix: "set agents.claudeCode.enabled to false in settings.json to turn Claude Code off",
  };
}

/** The fix of the line while the adapter is off: how to turn it on, and what that brings. */
export function residualsOffFix(list: readonly ClaudeCodeResidual[] = CLAUDE_CODE_RESIDUALS): string {
  const on = "set agents.claudeCode.enabled to true in settings.json";
  return list.length === 0 ? on : `${on}; it then runs with its documented residual risks: ${named(list)}`;
}

/**
 * The session-start warnings of a harness: the residuals' on `claudeCode` (empty otherwise), and
 * a log line the first time a session starts with them.
 */
export function residualStartWarnings(list: readonly ClaudeCodeResidual[], log: (message: string) => void): (harness: Harness) => AgentWarning[] {
  let told = false;
  return (harness) => {
    const w = harness === "claudeCode" ? residualsWarning(list) : undefined;
    if (w === undefined) return [];
    if (!told) {
      told = true;
      log(`${w.message} (${w.fix})`);
    }
    return [w];
  };
}
