// The `media.capabilities` kind (6A plan Task 13; v2 since 6B-1 Task 8, Decision 19): the
// capability probe's report (per codec, profile and bit depth, with guidance for every gap; the
// encoders that passed their test clip, with intra-only speed and session limit), the GPU and
// the worker, answered by a warm worker. It takes no params and no files; equal
// submissions coalesce while one is queued or running (`dedupe`). The RPC caches the answer
// for the server's run (`apps/finisherd/src/media/caps.ts`).
import type { KindSpec } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";

export const MEDIA_CAPABILITIES = "media.capabilities";

/** `media.capabilities` v2 (the answer is `MediaCapabilities`; v1's `Legacy*` shape is gone). */
export function mediaCapabilitiesKind(): KindSpec<Record<string, never>, unknown> {
  return {
    kind: MEDIA_CAPABILITIES,
    version: 2,
    family: "media",
    scopes: ["server.read"],
    resources: [],
    warm: true,
    defaultPriority: "interactive",
    qos: "normal",
    // Opening an adapter can take a while on a cold machine (a software one compiles shaders).
    timeoutS: 60,
    stallS: 30,
    maxAttempts: 2,
    dedupe: () => MEDIA_CAPABILITIES,
  };
}

/** Registers the kind (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry) => registry.registerKind(mediaCapabilitiesKind());
