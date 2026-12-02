// The customise feature (8I Task 10; plugins-first-class §4.8): `customise.get`, `customise.names`
// and `customise.set`, with their rules. Payloads are in `customise.ts`.
//
// Reading a project's values or names is `project.read`; the server-wide answer (no `projectId`)
// is `server.read` too. Writing is a person's: `settings.admin` is human-only, so an agent, an MCP
// client or `fin` (`local`) never holds it, and the console confirms it with a challenge code.
import { Rpc } from "effect/rpc";
import { CustomiseGetPayload, CustomiseGetSuccess, CustomiseNamesPayload, CustomiseNamesSuccess, CustomiseSetPayload, CustomiseSetSuccess } from "../customise.ts";
import { FinError } from "../errors.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("customise.get", { payload: CustomiseGetPayload, success: CustomiseGetSuccess, error: FinError }),
  Rpc.make("customise.names", { payload: CustomiseNamesPayload, success: CustomiseNamesSuccess, error: FinError }),
  Rpc.make("customise.set", { payload: CustomiseSetPayload, success: CustomiseSetSuccess, error: FinError }),
] as const;

// A closed project is served from what is indexed, never reopened (`projectReach`): reading needs no `project.write`.
const PROJECT_REACH: ReadonlyArray<ResolverName> = ["projectReach"];

export const RULES: RulesFor<typeof RPCS> = {
  "customise.get": { scopes: ["project.read"], resolve: PROJECT_REACH, escalate: (p) => (p.projectId === undefined ? ["server.read"] : []) },
  "customise.names": { scopes: ["project.read"], resolve: PROJECT_REACH, escalate: (p) => (p.projectId === undefined ? ["server.read"] : []) },
  // The project's folder is captured at resolution and checked as a read's is: the write lands there.
  "customise.set": { scopes: ["settings.admin"], resolve: PROJECT_REACH },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
