// The presence feature (#230 module; arch D50, #321): `presence.subscribe` and `presence.update`,
// with their rules and stream. Payloads and items are in `presence.ts`.
//
// A subscriber reads the project (`project.events`'s rule). An update without a drag only shows
// where its sender looks: `project.read`, allowed on a protected branch, never a write. A drag is a
// prospective write (`tx.commit`'s escalation): `project.write`, and its branch (`state.drag.
// branch`) is a target the policy stage checks as any write's (agent branch limits, protected
// branches). It is not in `WRITE_RPCS`: no record goes through the store's guard.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { PresenceItem, PresenceSubscribePayload, PresenceUpdatePayload, PresenceUpdateSuccess } from "../presence.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("presence.subscribe", { payload: PresenceSubscribePayload, success: PresenceItem, error: FinError, stream: true }),
  Rpc.make("presence.update", { payload: PresenceUpdatePayload, success: PresenceUpdateSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

export const RULES: RulesFor<typeof RPCS> = {
  "presence.subscribe": { scopes: ["project.read"], resolve: PROJECT },
  "presence.update": {
    scopes: ["project.read"],
    resolve: BRANCH,
    targets: ["state.drag.branch"],
    escalate: (p) => (p.state?.drag !== undefined ? ["project.write"] : []),
  },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["presence.subscribe"];
