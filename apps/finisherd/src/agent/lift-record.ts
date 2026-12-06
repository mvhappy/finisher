// The decision record of a chain call a remembered allow let through (#747, plugins §3.8 item 6).
// A rule's `ask` lifted by a person's remembered allow opens no card, so the call is recorded as
// the provider path records a policy decision (`provider-requests.ts`): an `approval` node in the
// session's active run, `{kind: "rule", decision: "allow", by: "policy", reason: "remembered",
// rule, layer, command, spelling?}`. `rule` and `layer` are the ask's that was lifted; `spelling`
// is the name the call used when it is not `command` (a plugin command run by an old name, as a
// card's `Subject.spelling`). The approval node's payload is a tolerant record (contracts `agent-payloads.ts`). Best
// effort: the call goes ahead whatever happens here (a failure is logged: `wiring.ts` passes the
// server's log, #758), and a session with no active run (a hand-minted credential) records
// nothing, as for a card's node. Which calls are recorded: `command-rules.ts`.
import { isAgentSession } from "@finisher/contracts";
import { Effect } from "effect";
import { spellingOf } from "./approvals/index.ts";
import type { LiftPort } from "./grant-port.ts";

/** What the port needs of the runtime. */
export interface LiftSink {
  approvalLifted(sessionId: string, payload: Record<string, unknown>): Promise<void>;
}

export function liftPort(runtime: LiftSink, log: (m: string, d?: Record<string, unknown>) => void = () => {}): LiftPort {
  return (input, lift) =>
    Effect.promise(async () => {
      if (!isAgentSession(input.principal)) return;
      try {
        const spelling = spellingOf(lift.command, input.tag, input.payload);
        const payload = { kind: "rule", decision: "allow", by: "policy", reason: "remembered", rule: lift.rule, layer: lift.layer, command: lift.command, ...(spelling === undefined ? {} : { spelling }) };
        await runtime.approvalLifted(input.principal.id, payload);
      } catch (e) {
        log("agent runtime: a lifted call's decision could not be recorded", { session: input.principal.id, command: lift.command, error: String(e) });
      }
    });
}
