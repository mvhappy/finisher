// The model image limits more than one side reads (arch D52, #324; #331): one JSON
// (`../images.json`) that `fin` reads too (`crates/fin/src/images.rs`), so the built-in loop's
// side cap and the size `fin look` fits a default frame to cannot drift apart. Decoded through
// a schema when the module loads; never hand-copied into a constant elsewhere.
import { Schema } from "effect";
import imagesJson from "../images.json" with { type: "json" };

export const ImagesSchema = Schema.Struct({
  version: Schema.Number,
  /** The images a model is shown: the longest side in pixels (`fin look`'s default fits it). */
  modelImage: Schema.Struct({ maxSide: Schema.Number }),
});
export type Images = typeof ImagesSchema.Type;

export const IMAGES: Images = Schema.decodeUnknownSync(ImagesSchema)(imagesJson);
