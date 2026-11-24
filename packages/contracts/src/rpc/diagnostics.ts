// The diagnostics feature (#230): the `diagnostics.*` RPCs (plan D, Decision 32; scope
// `diagnostics`), their rules and their streams (none). Payloads are in `diagnostics.ts`.
import { Rpc } from "effect/rpc";
import { DiagnosticsConsentPayload, DiagnosticsConsentSuccess, DiagnosticsExportPayload, DiagnosticsExportSuccess, DiagnosticsProjectPayload, DiagnosticsProjectSuccess, DiagnosticsPurgePayload, DiagnosticsPurgeSuccess, DiagnosticsRecordPayload, DiagnosticsRecordSuccess, DiagnosticsStatusPayload, DiagnosticsStatusSuccess } from "../diagnostics.ts";
import { FinError } from "../errors.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

const PROJECT: ReadonlyArray<ResolverName> = ["project"];

export const RPCS = [
  Rpc.make("diagnostics.status", { payload: DiagnosticsStatusPayload, success: DiagnosticsStatusSuccess, error: FinError }),
  Rpc.make("diagnostics.export", { payload: DiagnosticsExportPayload, success: DiagnosticsExportSuccess, error: FinError }),
  Rpc.make("diagnostics.purge", { payload: DiagnosticsPurgePayload, success: DiagnosticsPurgeSuccess, error: FinError }),
  Rpc.make("diagnostics.project", { payload: DiagnosticsProjectPayload, success: DiagnosticsProjectSuccess, error: FinError }),
  Rpc.make("diagnostics.consent", { payload: DiagnosticsConsentPayload, success: DiagnosticsConsentSuccess, error: FinError }),
  Rpc.make("diagnostics.record", { payload: DiagnosticsRecordPayload, success: DiagnosticsRecordSuccess, error: FinError }),
] as const;

export const RULES: RulesFor<typeof RPCS> = {
  "diagnostics.status": { scopes: ["diagnostics.read"] },
  // Redacted for a caller that is not a person; the content itself is human-only (Decision 22).
  "diagnostics.export": {
    scopes: ["diagnostics.read"],
    escalate: (p) => (p.content === true ? ["diagnostics.admin"] : []),
    unconfirmed: "readOnly",
  },
  "diagnostics.purge": { scopes: ["diagnostics.admin"] },
  // Setting `never` stays open; clearing it binds every collaborator.
  "diagnostics.project": {
    scopes: ["diagnostics.read"],
    resolve: PROJECT,
    escalate: (p) => (p.collect === "default" ? ["diagnostics.admin"] : []),
  },
  // Every consent change needs a person; training on, the app's onboarding question alone.
  "diagnostics.consent": {
    scopes: ["diagnostics.admin"],
    deviceOnly: (p) => p.purpose === "training" && p.value === "on",
  },
  "diagnostics.record": { scopes: ["diagnostics.record"] },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
