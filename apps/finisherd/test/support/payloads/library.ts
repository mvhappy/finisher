// Sample payloads of the `library.*` RPCs; the mapped type makes a missing one a type error here.
import type { FinRpcTag } from "./shared.ts";

export const LIBRARY_PAYLOADS: { readonly [T in Extract<FinRpcTag, `library.${string}`>]: Record<string, unknown> } = {
  "library.add": { root: "/nowhere/library" },
  "library.remove": { id: "nowhere" },
  "library.set": { id: "nowhere", paused: true },
  "library.list": {},
  "library.status": { id: "nowhere" },
  "library.files": { id: "nowhere" },
  "library.file": { id: "nowhere", path: "a.mov" },
  "library.search": { query: "interview" },
  "library.lookup": { fingerprints: ["fp1:0000"] },
  "library.scan": { id: "nowhere" },
  "library.watch": {},
};
