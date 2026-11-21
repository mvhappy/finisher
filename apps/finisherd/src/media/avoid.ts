// What a media job must not open (6B-1 Task 8 review round 2; sub-project 6 spec §26.6): the
// cached capability report's `dropped` decoders (a one-frame fixture failed or timed out) and
// `excluded` encoders (a test clip failed or hung), as `fin_media::jobs::BackendAvoid`. The
// kinds that open video decoders or encoders (`media.look`, `media.thumbs`, `media.frames`, `media.proxy`,
// `media.probeDeep`) put it in their `prepare`'s `extra.avoid`, and the worker opens from the
// rest of its backends without probing again (fin-workers `media/backends.rs`). The report as
// it stands when the job is prepared: none yet (or one that left nothing out) sends nothing,
// and the worker opens from its full set.
import type { BackendAvoid, BackendRef } from "@finisher/core-types";

const refs = (list: unknown): BackendRef[] =>
  Array.isArray(list)
    ? list.flatMap((x: { backend?: unknown; codec?: unknown } | null) =>
        typeof x?.backend === "string" && typeof x.codec === "string" ? [{ backend: x.backend, codec: x.codec as BackendRef["codec"] }] : [],
      )
    : [];

/** The avoid set of `report` (a v2 answer; anything else avoids nothing). */
export function avoidOf(report: unknown): BackendAvoid {
  const r = typeof report === "object" && report !== null ? (report as { dropped?: unknown; excluded?: unknown }) : {};
  const decoders = refs(r.dropped);
  const encoders = refs(r.excluded);
  return { ...(decoders.length === 0 ? {} : { decoders }), ...(encoders.length === 0 ? {} : { encoders }) };
}

/** `{ avoid }` for a kind's `extra`, or nothing when `report` leaves nothing out. */
export function avoidExtra(report: unknown): { readonly avoid?: BackendAvoid } {
  const avoid = avoidOf(report);
  return avoid.decoders === undefined && avoid.encoders === undefined ? {} : { avoid };
}
