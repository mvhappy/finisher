// The asset file limits (plan 7G Decision 10; spec 7 §11.1): one JSON (`../limits.json`) that
// fin-probe and `fin` read too (`crates/fin-probe/src/place.rs`, `crates/fin/src/limits.rs`), so
// the server's refusal and `fin`'s pre-check cannot drift apart. Decoded through a schema when the
// module loads.
import { Schema } from "effect";
import limitsJson from "../limits.json" with { type: "json" };

export const LimitsSchema = Schema.Struct({
  version: Schema.Number,
  /** The largest file each kind may be, in bytes: 2 GiB a media file or image, 16 MiB an SVG or Lottie template. */
  assetMaxBytes: Schema.Struct({ media: Schema.Number, image: Schema.Number, svg: Schema.Number, lottieTemplate: Schema.Number }),
});
export type Limits = typeof LimitsSchema.Type;

export const LIMITS: Limits = Schema.decodeUnknownSync(LimitsSchema)(limitsJson);
