// Sample payloads of the `project.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const PROJECT_PAYLOADS: { readonly [T in Extract<FinRpcTag, `project.${string}`>]: Record<string, unknown> } = {
  "project.create": { dir: "/nowhere/never-created", name: "X", rate: "30" },
  "project.open": { dir: "/nowhere/never-opened" },
  "project.list": {},
  "project.status": { projectId: P },
  "project.close": { projectId: P },
  "project.takeover": { projectId: P, confirm: false },
  "project.verify": { projectId: P },
  "project.rebuild": { projectId: P },
  "project.compact": { projectId: P },
  "project.recover": { projectId: P },
  "project.acknowledgeRewind": { projectId: P, branch: "main", generation: 1 },
  "project.acknowledgeSalvage": { projectId: P, copy: "x" },
  "project.events": { projectId: P },
};
