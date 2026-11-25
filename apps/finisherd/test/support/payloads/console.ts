// Sample payloads of the `console.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const CONSOLE_PAYLOADS: { readonly [T in Extract<FinRpcTag, `console.${string}`>]: Record<string, unknown> } = {
  "console.challenge": {},
};
