// Sample payloads of the `registry.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const REGISTRY_PAYLOADS: { readonly [T in Extract<FinRpcTag, `registry.${string}`>]: Record<string, unknown> } = {
  "registry.list": {},
  "registry.status": { id: "team" },
  "registry.add": { cfg: { id: "team", path: "/nowhere/registry" }, root: { kind: "sha256", sha256: "0".repeat(64) } },
  "registry.remove": { id: "team" },
  "registry.forget": { rootSha256: "0".repeat(64) },
  "registry.refresh": {},
};
