// Sample payloads of the `customise.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P } from "./shared.ts";

export const CUSTOMISE_PAYLOADS: { readonly [T in Extract<FinRpcTag, `customise.${string}`>]: Record<string, unknown> } = {
  "customise.get": { projectId: P },
  "customise.names": { projectId: P, kind: "captionStyle" },
  "customise.set": { layer: "local", projectId: P, key: "ui.theme", value: null },
};
