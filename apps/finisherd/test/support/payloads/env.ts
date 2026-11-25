// Sample payloads of the `env.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const ENV_PAYLOADS: { readonly [T in Extract<FinRpcTag, `env.${string}`>]: Record<string, unknown> } = {
  "env.describe": {},
  "env.name": { name: "Sample studio" },
  "env.adopt": {},
  "env.reset": {},
  "env.rotateIdentity": {},
};
