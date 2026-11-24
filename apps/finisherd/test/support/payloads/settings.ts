// Sample payloads of the `settings.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const SETTINGS_PAYLOADS: { readonly [T in Extract<FinRpcTag, `settings.${string}`>]: Record<string, unknown> } = {
  "settings.write": { path: "server.origins", value: [] },
};
