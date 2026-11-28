// The asset file limits (plan 7G Decision 10, split by #869; spec 7 §11.1): one JSON
// (`../limits.json`) that fin-probe and `fin` read too (`crates/fin-probe/src/place.rs`,
// `crates/fin/src/limits.rs`), so the server's refusal and `fin`'s pre-check cannot drift apart
// within one build. Decoded through a schema when the module loads.
import { Schema } from "effect";
import limitsJson from "../limits.json" with { type: "json" };

const Kinds = <S extends Schema.Top>(s: S) => Schema.Struct({ media: s, image: s, svg: s, lottieTemplate: s });

export const LimitsSchema = Schema.Struct({
  version: Schema.Literal(2),
  /** A file an agent places into `assets/` (copied by the server): 2 GiB a media file or image, 16 MiB an SVG or Lottie template. */
  placedMaxBytes: Kinds(Schema.Number),
  /** A file linked where it lies (nothing copied): `null` is no limit (a media file or image); 16 MiB an SVG or Lottie template, which are read whole. */
  linkedMaxBytes: Kinds(Schema.NullOr(Schema.Number)),
});
export type Limits = typeof LimitsSchema.Type;
/** The kinds the table limits. */
export type LimitKind = keyof Limits["placedMaxBytes"];
/** A placed copy or a linked file. */
export type LimitUse = "placed" | "linked";

export const LIMITS: Limits = Schema.decodeUnknownSync(LimitsSchema)(limitsJson);

/** The largest file of `kind` for `use`; `undefined` for no limit (or a kind the table does not list). */
export function maxBytes(use: LimitUse, kind: string): number | undefined {
  const table: Record<string, number | null> = use === "placed" ? LIMITS.placedMaxBytes : LIMITS.linkedMaxBytes;
  return table[kind] ?? undefined;
}
