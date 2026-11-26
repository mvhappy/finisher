// The frame reader under the read path rules (#570; spec agent §7.4, decided 2026-11-25): the
// built-in loop's frame reader (`tool-images.ts`) is in the read family, so before it opens a
// frame the frame's real path is decided as a `workspace_read` of that path by the same engine as
// the workspace tools (`permissions.ts` `explain`, `workspace-rules.ts`): `deny tool:Read(*.png)`,
// a `tool:workspace_read(…)` rule, a portable `${workspace}` or `${project}` deny, or any other
// read-family deny covering it withholds the frame.
//
// - **deny:** withheld; the frame's label names the rule and its layer.
// - **ask:** withheld too, with no card: a frame is not a call the model made, a result names up
//   to 8, and each is decided again before every request that would show it, so a card per frame
//   would ask a person again and again about files no call named. The label names the rule.
// - **Fail closed:** a deny only for want of time (`Explained.late`: a rule folder, an unresolved
//   `${workspace}`, a path that did not answer), rules that cannot be read, or a session unknown
//   to the store withhold it, the label saying which (a rule's id, never a host path; §9.1).
// - **allow:** the reader opens it as before.
//
// The `fin` call whose result named the frame is not decided here: `fin` calls stay under the
// command rules and the sandbox, whatever paths their argv names (`workspace-rules.ts` passes them on).
import type { Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import type { ProviderPermissions } from "../permissions.ts";
import { type FrameGate, type FrameReader, type FrameRuled, localFrameReader } from "./tool-images.ts";
import { lateWhat } from "./workspace-rules.ts";

/** The read-family tool a frame is decided as (`path-rules.ts` `READS`): its rules and every read rule meet it. */
export const FRAME_TOOL = "workspace_read";

export interface FrameRulesDeps {
  readonly permissions: Pick<ProviderPermissions, "explain">;
  readonly session: (sessionId: string) => Session | undefined;
}

const ruled = (note: string): FrameRuled => ({ refused: "ruled", note });

/** The gate `localFrameReader` asks before it opens a frame (module docs). */
export function frameRules(d: FrameRulesDeps): FrameGate {
  return async (ctx, path) => {
    const s = d.session(ctx.sessionId);
    if (s === undefined || s.projectId !== ctx.projectId) return ruled("withheld: Finisher does not know this session");
    const decided = await Effect.runPromiseExit(d.permissions.explain(s, { tool: FRAME_TOOL, input: { path } }));
    if (Exit.isFailure(decided)) return ruled("withheld: Finisher could not read its rules; call fin again later");
    const x = decided.value;
    if (x.decision === "allow") return undefined;
    const rule = `Finisher's rule ${x.rule ?? "?"} (${x.layer ?? "?"} layer)`;
    if (x.decision === "deny") return ruled(x.late === undefined ? `withheld by ${rule}` : `withheld: ${lateWhat(x.late)}, so the rules hold this frame`);
    return ruled(`${rule} asks a person before this file is read, and a frame raises no card; read it with workspace_read to ask, and a remembered allow of that read shows it here too`);
  };
}

/**
 * The built-in loop's frame reader as the server wires it (`wiring.ts`): the local reader with the
 * read path rules in front (module docs). One constructor, so no wiring can leave the rules out.
 */
export const ruledFrameReader = (dirOf: (projectId: string) => string | undefined, d: FrameRulesDeps): FrameReader => localFrameReader(dirOf, frameRules(d));
