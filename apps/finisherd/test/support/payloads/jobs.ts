// Sample payloads of the `jobs.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const JOBS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `jobs.${string}`>]: Record<string, unknown> } = {
  "jobs.submit": { kind: "test.echo", params: { value: 1 } },
  "jobs.get": { job: "01dddddddddddddddddddddddd" },
  "jobs.list": {},
  "jobs.wait": { ids: ["01dddddddddddddddddddddddd"], timeoutMs: 1 },
  "jobs.watch": {},
  "jobs.cancel": { job: "01dddddddddddddddddddddddd" },
  "jobs.pause": { job: "01dddddddddddddddddddddddd" },
  "jobs.resume": { job: "01dddddddddddddddddddddddd" },
  "jobs.workers": {},
};
