// The one place a Codex instance's server requests go (plan 7E Task 10; Decision 3's single
// `ServerRequestPort`, 7D's `RequestPort` shape): `session.ts` serves every request through a
// `CodexRequestPort` once the instance's check passed. Until Task 11's `codex/permissions.ts`
// (approvals through the runtime) and Task 12's `codex/shell.ts` (Finisher's `shell`) plug in,
// `refusingPort` answers each request at once and **never with an allow**:
//
// - `item/commandExecution/requestApproval`, `item/fileChange/requestApproval` → `decline`
//   ("the agent will continue the turn"); the legacy `execCommandApproval`/`applyPatchApproval`
//   → `denied`;
// - `item/tool/call` (Finisher's `shell`) → `success: false` with a text saying it did not run;
// - `item/permissions/requestApproval` → an empty grant; `mcpServer/elicitation/request` →
//   `decline`;
// - `item/tool/requestUserInput`, `account/chatgptAuthTokens/refresh`, `attestation/generate`
//   and any request this pin does not know → a JSON-RPC error (Finisher holds no tokens and has
//   no user-input path for CLIs in v1).
//
// Each refusal is also a `notice {providerRequestRefused: {method}}` on the instance.
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../../errors.ts";
import type { RuntimeAnswer } from "../adapter.ts";
import type { ServerReply, ServerRequest, ServerRequestPort } from "./rpc.ts";

/** The session's port: the rpc's dispatch, plus what the session asks of it. */
export interface CodexRequestPort extends ServerRequestPort {
  /** The runtime's answer to a `request` event this port emitted (Task 11); an error when it made none. */
  respond?(id: string, a: RuntimeAnswer): FinError | null;
  /**
   * Before `turn/interrupt` (Decision 16): every request still open is answered now (an open
   * `item/tool/call` with `success: false`), so Codex is not left waiting on Finisher.
   */
  interrupting?(): Promise<void>;
  /** The instance is gone: nothing more is answered. */
  closed?(): void;
}

/** What makes a port for one instance: `emit` puts an event on that instance. */
export type RequestPortFactory = (emit: (e: ProviderEvent) => void) => CodexRequestPort;

const NOT_RUN = "Finisher did not run this call: its commands are not available in this session yet.";

/** The refusal of `r` (never an allow). */
export function refusal(r: ServerRequest): ServerReply {
  switch (r.method) {
    case "item/commandExecution/requestApproval":
      return { method: r.method, result: { decision: "decline" } };
    case "item/fileChange/requestApproval":
      return { method: r.method, result: { decision: "decline" } };
    case "execCommandApproval":
      return { method: r.method, result: { decision: { denied: { rejection: "Finisher runs no command of Codex's own" } } } };
    case "applyPatchApproval":
      return { method: r.method, result: { decision: { denied: { rejection: "Finisher did not approve this patch" } } } };
    case "item/tool/call":
      return { method: r.method, result: { contentItems: [{ type: "inputText", text: NOT_RUN }], success: false } };
    case "item/permissions/requestApproval":
      return { method: r.method, result: { permissions: {} } };
    case "mcpServer/elicitation/request":
      return { method: r.method, result: { action: "decline" } };
    default:
      return { error: { code: -32601, message: "Finisher does not answer this request" } };
  }
}

/** The refuse-by-default port (Tasks 11–12 replace it): each request refused at once, and noticed. */
export function refusingPort(emit: (e: ProviderEvent) => void): CodexRequestPort {
  let open = true;
  return {
    request: (r) =>
      Effect.sync(() => {
        if (open) emit({ type: "notice", name: "providerRequestRefused", details: { harness: "codex", method: r.method === "unknown" ? r.name : r.method } });
        return refusal(r);
      }),
    respond: (id) => finError("INVALID_REQUEST", "no such Codex request", { harness: "codex", id }),
    interrupting: async () => {},
    closed: () => {
      open = false;
    },
  };
}
