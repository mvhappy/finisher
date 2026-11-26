// The `media.encoderQuality` kind (6E Task 30, OD4): the per-machine quality check of the
// hardware video encoders the capability answer lists, run cold by the `media` family (the
// `worker` profile) in the `hwenc` pool. The server submits it as its own job (`system`/`media`,
// `media/encoder-quality.ts`) when an answer lists a hardware encoder without a current result,
// and `fin media caps --requalify` asks again; equal submissions coalesce. Its answer is kept in
// server data only (`<serverData>/media/encoder-quality.json`); the job writes no files.
import type { EncoderQualityParams, EncoderQualityResult } from "@finisher/core-types";
import type { KindSpec } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { MEDIA_ENCODER_QUALITY } from "../../media/encoder-quality.ts";

export { MEDIA_ENCODER_QUALITY };
/** 60 frames at 1080p a hardware encoder takes well under a second; a few encoders, a software decode each, and `ENCODER_HUNG`'s deadline for one that hangs. */
export const ENCODER_QUALITY_TIMEOUT_S = 300;

/** `media.encoderQuality` v1. */
export function mediaEncoderQualityKind(): KindSpec<EncoderQualityParams, EncoderQualityResult> {
  return {
    kind: MEDIA_ENCODER_QUALITY,
    version: 1,
    family: "media",
    scopes: ["server.read"],
    resources: ["hwenc"],
    warm: false,
    defaultPriority: "background",
    qos: "background",
    timeoutS: ENCODER_QUALITY_TIMEOUT_S,
    maxAttempts: 1,
    dedupe: (p) => JSON.stringify([MEDIA_ENCODER_QUALITY, p.encoders ?? []]),
  };
}

/** Registers the kind (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry) => registry.registerKind(mediaEncoderQualityKind());
