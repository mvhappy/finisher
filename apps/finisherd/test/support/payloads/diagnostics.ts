// Sample payloads of the `diagnostics.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const DIAGNOSTICS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `diagnostics.${string}`>]: Record<string, unknown> } = {
  "diagnostics.status": {},
  "diagnostics.export": {},
  "diagnostics.purge": { selector: "all" },
  "diagnostics.project": { projectId: P, collect: "never" },
  "diagnostics.consent": { purpose: "diagnostics", value: "off" },
  "diagnostics.record": { kind: "cli.command", kv: 1, payload: {} },
};
