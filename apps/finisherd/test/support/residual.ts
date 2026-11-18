// A must-deny probe kept as a documented residual of the Claude Code adapter (spec §8.6.4, owner
// 2026-11-16 "ship"): the probe stays in its suite, marked by the residual's id, instead of being
// deleted or skipped silently. See `src/agent/claude/residuals.ts` for when to use it.
import { test } from "vitest";
import { CLAUDE_CODE_RESIDUALS, type ClaudeCodeResidual } from "../../src/agent/claude/residuals.ts";

/**
 * Marks the must-deny probe `name` as the open residual `id`:
 *
 * - with `probe`, an expected failure (`test.fails`): it passes while the probe still fails (the
 *   residual is open) and fails once the probe passes, so the fix also removes the residual and
 *   turns this back into a plain `test`;
 * - without, a `test.todo` naming the residual.
 *
 * `id` must be in the residuals list (`CLAUDE_CODE_RESIDUALS` unless `o.residuals` is given):
 * an unlisted id throws when the suite is collected, so no probe is parked without its residual.
 */
export function pendingMustDeny(id: string, name: string, probe?: () => unknown, o: { residuals?: readonly ClaudeCodeResidual[] } = {}): void {
  const residual = (o.residuals ?? CLAUDE_CODE_RESIDUALS).find((r) => r.id === id);
  if (residual === undefined) throw new Error(`${id} is not in CLAUDE_CODE_RESIDUALS: record the residual before parking its probe`);
  const title = `[residual ${residual.id}, class ${residual.class}] ${name}`;
  if (probe === undefined) test.todo(title);
  else test.fails(title, probe);
}
