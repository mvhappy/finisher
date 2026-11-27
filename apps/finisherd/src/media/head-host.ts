// The head a look or a listen read (#688): the handler reads the branch's rev and generation
// together and leaves the generation in its job's host state (`HeadHost`), beside the rev in its
// params. The kinds' identity (`lookDedupe`, `listenDedupe`) keys on both: after a rewind the
// branch may reach the same rev again with other contents, and a job of the earlier generation
// must not answer for it, since `fin` marks what a look or a listen answered as read.
import type { Generation } from "@finisher/contracts";

/** A look's or a listen's host state: the generation of the head its handler read. */
export interface HeadHost {
  readonly generation: Generation;
}

/** The generation a job's host state names, as a part of its dedupe key; `null` for none (a job submitted without one). */
export function generationKey(host: unknown): readonly [string, number] | null {
  const g = (host as { generation?: Partial<Generation> } | null | undefined)?.generation;
  return typeof g?.incarnation === "string" && typeof g.n === "number" ? [g.incarnation, g.n] : null;
}
