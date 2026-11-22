// The faces an SVG's text is checked and drawn with (#275, host half). An SVG's families are what
// its faceless `media.svgCheck` pass answers (`fonts`: usvg's, as written, sorted); finisherd never
// parses the SVG itself. They resolve against the project's pins as the look worker resolves them
// (`fin-workers/src/media/svgs.rs`): every pin whose family is one of them, exactly as written, a
// CSS generic family never (`fin_graphics::svg::is_generic_family`), as `{sha256, face}` sorted and
// without duplicates. A face's bytes are where the look worker reads them: the server's font cache
// (`<cache>/<sha256>`), else the manifest's font asset file of that SHA-256; a face with neither is
// left out, as the look cannot draw it either (its family's part skip there is `faceMissing`, not
// retryable, when none of its faces has bytes).
import { lstatSync } from "node:fs";
import { join } from "node:path";
import type { SvgFace, SvgFacesRefused } from "@finisher/core-types";

/** fin-graphics' generic families (never pinned). */
const GENERIC = ["serif", "sans-serif", "monospace", "cursive", "fantasy"];

/** A face to check with, and the file its bytes are read from (the kind's `prepare` copies it). */
export interface FaceSource extends SvgFace {
  readonly path: string;
}

/** Whether `family` is a CSS generic family (ASCII case ignored, as fin-graphics). */
export function isGenericFamily(family: string): boolean {
  const f = family.toLowerCase();
  return GENERIC.includes(f);
}

interface PinLike {
  readonly family?: unknown;
  readonly sha256?: unknown;
  readonly face?: unknown;
}

const order = (a: SvgFace, b: SvgFace): number => (a.sha256 < b.sha256 ? -1 : a.sha256 > b.sha256 ? 1 : a.face - b.face);

/** `faces` sorted (by SHA-256, then index) and without duplicates, as the worker sorts them. */
export function sortedFaces<F extends SvgFace>(faces: ReadonlyArray<F>): F[] {
  const out: F[] = [];
  for (const f of [...faces].sort(order)) {
    const last = out.at(-1);
    if (last === undefined || order(last, f) !== 0) out.push(f);
  }
  return out;
}

/** The faces `pins` (a project's `fonts.pins`) give `families`: every pin of a named, non-generic family. */
export function facesFor(families: ReadonlyArray<string>, pins: Readonly<Record<string, PinLike>> | undefined): SvgFace[] {
  const wanted = new Set(families.filter((f) => !isGenericFamily(f)));
  const faces: SvgFace[] = [];
  for (const p of Object.values(pins ?? {})) {
    if (typeof p.family !== "string" || !wanted.has(p.family) || typeof p.sha256 !== "string" || typeof p.face !== "number") continue;
    faces.push({ sha256: p.sha256, face: p.face });
  }
  return sortedFaces(faces);
}

/** The faces in a verdict's key and a job's identity: `sha256:face`, sorted, comma-separated ("" for none). */
export function facesKey(faces: ReadonlyArray<SvgFace>): string {
  return sortedFaces(faces)
    .map((f) => `${f.sha256}:${f.face}`)
    .join(",");
}

/** A look's listing of a kept refusal of the faced check of `faces` (`SvgChecked.facesRefused`): its code and `details.reason`. */
export function facesRefused(faces: ReadonlyArray<SvgFace>, error: { readonly code: string; readonly details?: unknown }): SvgFacesRefused {
  const reason = (error.details as { reason?: unknown } | undefined)?.reason;
  return { faces: faces.map((f) => ({ sha256: f.sha256, face: f.face })), code: error.code, ...(typeof reason === "string" ? { reason } : {}) };
}

/** Whether a check's answered faces are the ones asked for. */
export const sameFaces = (a: ReadonlyArray<SvgFace> | undefined, b: ReadonlyArray<SvgFace> | undefined): boolean => facesKey(a ?? []) === facesKey(b ?? []);

interface ManifestFontsLike {
  readonly fonts?: {
    readonly cache?: string | null;
    readonly files?: ReadonlyArray<{ readonly sha256: string; readonly original: { readonly path: string } }>;
  };
}

/** Whether `path` is a regular file (not a link), as the worker's no-follow opener wants it. */
const isFile = (path: string): boolean => {
  try {
    return lstatSync(path).isFile();
  } catch {
    return false;
  }
};

/** Each of `faces` with the file its bytes are read from (a look's manifest's font sources); one with none is left out. */
export function faceSources(faces: ReadonlyArray<SvgFace>, manifest: ManifestFontsLike): FaceSource[] {
  const cache = manifest.fonts?.cache ?? undefined;
  const files = manifest.fonts?.files ?? [];
  const out: FaceSource[] = [];
  for (const f of faces) {
    const cached = cache === undefined ? undefined : join(cache, f.sha256);
    const path = cached !== undefined && isFile(cached) ? cached : files.find((x) => x.sha256 === f.sha256)?.original.path;
    if (path !== undefined) out.push({ sha256: f.sha256, face: f.face, path });
  }
  return out;
}
