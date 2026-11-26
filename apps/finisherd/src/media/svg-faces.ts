// The faces an SVG's text is checked and drawn with (#275, host half). An SVG's families are what
// its faceless `media.svgCheck` pass answers (`fonts`: usvg's, as written, sorted); finisherd never
// parses the SVG itself. They resolve against the project's pins as the look worker resolves them
// (`fin-workers/src/media/svgs.rs`): every pin whose family is one of them, exactly as written, a
// CSS generic family never (`fin_graphics::svg::is_generic_family`), as `{sha256, face}` sorted and
// without duplicates. A face's bytes are where the look worker reads them (`fin-workers`'
// `media/fonts.rs`), checked as it checks them: the server's font cache's `<cache>/<sha256>` (a
// regular file, not a link, of at most 64 MiB, whose bytes hash to its name), else a manifest font
// asset file of that SHA-256 as the look's opener (`open_original`) takes it (an absolute path, its
// recorded size, mtime and file id, checked by that opener itself through fin-node
// `originalMatches`, #583: on Windows the whole `FileIdInfo` id, a ReFS 128-bit one too) whose
// bytes hash to it; a file failing that is passed over for the next (#130 review, 4: a corrupt
// cache file never shadows a good asset file). A face with none is left out, as the look cannot
// draw it either (its family's part skip there is `faceMissing`, not retryable, when none of its
// faces has bytes). A file's hash is kept by its identity (`identOf`), so an unchanged font is
// read once.
import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { type FileHandle, open } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { SvgFace, SvgFacesRefused } from "@finisher/core-types";
import { originalMatches } from "@finisher/fin-node";
import { CHUNK, identOf, MAX_FONT_FILE_BYTES } from "./font-stage.ts";
import { ORIGINAL_FS } from "./original-fs.ts";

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
    readonly files?: ReadonlyArray<{ readonly sha256: string; readonly original: Recorded & { readonly path: string } }>;
  };
}

/** Hashes kept, by file identity (past it the oldest go). */
const HASHES_KEPT = 1024;
const hashes = new Map<string, string>();
/** Opening a font file: never through a link, never blocking on a FIFO. */
const NO_FOLLOW = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);

/** What a manifest records of a file (`OriginalFile`): the worker opens it only when these still hold. */
interface Recorded {
  readonly size?: number;
  readonly mtimeNs?: string;
  readonly fileId?: string | null;
}

/**
 * The SHA-256 of the regular file at `path` (at most 64 MiB), or none; with `recorded` (a
 * manifest's asset file) only when the look worker's own opener takes it as that file (fin-node
 * `originalMatches`, #583), checked before a kept hash is used. The open, the opener's check and
 * the reads run as one call under the shared limiter for originals (#218): a stalled volume is none.
 */
function sha256Of(path: string, recorded: Recorded | undefined): Promise<string | undefined> {
  return ORIGINAL_FS.call(path, () => sha256Now(path, recorded), { kind: "read" }).catch(() => undefined);
}

async function sha256Now(path: string, recorded: Recorded | undefined): Promise<string | undefined> {
  let h: FileHandle | undefined;
  try {
    h = await open(path, NO_FOLLOW);
    const st = await h.stat({ bigint: true });
    if (!st.isFile() || st.size > BigInt(MAX_FONT_FILE_BYTES)) return undefined;
    // The handle hashed is the file the opener judged: its own size and mtime are the record's too.
    if (recorded !== undefined && (st.size !== BigInt(recorded.size ?? -1) || st.mtimeNs.toString() !== recorded.mtimeNs || !(await originalMatches(path, recorded)))) return undefined;
    const id = identOf(st);
    const known = hashes.get(id);
    if (known !== undefined) return known;
    const hash = createHash("sha256");
    const buf = Buffer.alloc(CHUNK);
    for (let at = 0; ; ) {
      const { bytesRead } = await h.read(buf, 0, buf.length, at);
      if (bytesRead === 0) break;
      at += bytesRead;
      if (at > MAX_FONT_FILE_BYTES) return undefined;
      hash.update(buf.subarray(0, bytesRead));
    }
    const sha = hash.digest("hex");
    if (hashes.size >= HASHES_KEPT) hashes.delete(hashes.keys().next().value as string);
    hashes.set(id, sha);
    return sha;
  } catch {
    return undefined;
  } finally {
    await h?.close().catch(() => undefined);
  }
}

const SHA256 = /^[0-9a-f]{64}$/;

/** Each of `faces` with the file its bytes are read from (a look's manifest's font sources, checked as the look checks them); one with none is left out. */
export async function faceSources(faces: ReadonlyArray<SvgFace>, manifest: ManifestFontsLike): Promise<FaceSource[]> {
  const cache = manifest.fonts?.cache ?? undefined;
  const files = manifest.fonts?.files ?? [];
  const out: FaceSource[] = [];
  for (const f of faces) {
    const candidates = [
      ...(cache === undefined || !SHA256.test(f.sha256) ? [] : [{ path: join(cache, f.sha256), recorded: undefined }]),
      ...files.filter((x) => x.sha256 === f.sha256 && isAbsolute(x.original.path)).map((x) => ({ path: x.original.path, recorded: x.original as Recorded | undefined })),
    ];
    for (const c of candidates) {
      if ((await sha256Of(c.path, c.recorded)) !== f.sha256) continue;
      out.push({ sha256: f.sha256, face: f.face, path: c.path });
      break;
    }
  }
  return out;
}
