// The `media.hash` kind (arch D40, plan arch-schema9 Task 11): the whole-file BLAKE3 of one
// project asset's file, for an asset whose probe did not hash it (a file over 256 MiB, or one
// added without a server probe) and for the re-read of Task 11 point 2.
//
// - **Worker:** the `library` family's `library.hash` read (`fin_library::hash_file`, through
//   `open_for_read` with no link followed and the read budget), over the same params
//   (`LibraryHashParams`): `root` is the folder the asset's location names (the project folder,
//   a library or a linked folder), `in/files.ndjson` one line (item `1`) with the location's
//   path and the size and mtime the host read before it checked the sampled fingerprint, so a
//   file that changes after that check is refused (`FILE_CHANGED`) rather than hashed.
// - **Priority:** `background`, `qos: background`, one `cpu` slot, a read budget of its own
//   (`readBps`, the library's when the root is one): the lowest work of the media pool.
// - **Settled** in `onSucceeded` (at least once, idempotent): the host's `settle` commits the
//   hash as the system author on each branch that asked (`media/hash-fill.ts`); an item that
//   failed settles nothing. The job's result is `{hash, settled}`: each branch's outcome, a
//   refusal to record included (logged by the host), which `asset.hash {wait}` answers.
// - One job per project, asset and fingerprint at a time, whichever branches ask:
//   `hash-fill.ts` keeps the jobs in flight.
import type { FinError } from "@finisher/contracts";
import type { LibraryHashParams } from "@finisher/core-types";
import { Effect } from "effect";
import { toFinError } from "../../errors.ts";
import type { KindSpec, PrepareCtx } from "../kinds.ts";

export const MEDIA_HASH = "media.hash";
/** The `library` family's `in/files.ndjson`. */
const FILES = "in/files.ndjson";
const HASH = /^blake3:[0-9a-f]{64}$/;

/** What the submitter leaves for the hooks (`SubmitSpec.host`): which asset, and the file as it was checked. */
export interface MediaHashHost {
  readonly projectId: string;
  readonly branch: string;
  readonly asset: string;
  /** The record's fingerprint the hash is for. */
  readonly fingerprint: string;
  /** The record's `contentHash` when this is a re-read (Task 11 point 2). */
  readonly prior?: string;
  /** The location's path below `root`, by component. */
  readonly rel: ReadonlyArray<string>;
  /** The file's stat when its sampled fingerprint was checked. */
  readonly file: { readonly size: number; readonly mtimeNs: string; readonly dev: string; readonly ino: string };
}

export interface MediaHashKindDeps {
  /**
   * Commits (or records) the hash `hash` of the file `host` names, read by job `job`, on each
   * branch that asked: each branch's outcome. Never fails the job (the hash was read): a
   * refusal is in its branch's outcome.
   */
  readonly settle: (host: MediaHashHost, hash: string, job: string) => Effect.Effect<Readonly<Record<string, unknown>>>;
}

/** The one line of `in/files.ndjson`: the file at `rel` with the size and mtime the host read. */
export function fileLine(host: Pick<MediaHashHost, "rel" | "file">): string {
  const components = host.rel.map((c) => Buffer.from(c, "utf8").toString("base64"));
  return `${JSON.stringify({ id: 1, rel: { components }, expect: { size: host.file.size, mtimeNs: host.file.mtimeNs } })}\n`;
}

const isHost = (h: unknown): h is MediaHashHost => {
  const v = h as Partial<MediaHashHost> | null;
  return (
    v !== null && typeof v === "object" && typeof v.projectId === "string" && typeof v.branch === "string" && typeof v.asset === "string" &&
    typeof v.fingerprint === "string" && Array.isArray(v.rel) && v.rel.every((c) => typeof c === "string") && typeof v.file === "object" && v.file !== null
  );
};

const noHost = (job: string): FinError => toFinError(new Error(`media.hash job ${job} carries no host state`));

/** `media.hash` v1. */
export function mediaHashKind(deps: MediaHashKindDeps): KindSpec<LibraryHashParams> {
  return {
    kind: MEDIA_HASH,
    version: 1,
    family: "library",
    scopes: ["project.read"],
    requiresProject: true,
    // The asset's root, read under the worker profile (params carry it canonical).
    reads: (_extra, p) => [p.root],
    resources: ["cpu"],
    defaultPriority: "background",
    qos: "background",
    timeoutS: 24 * 3600,
    stallS: 600,
    maxAttempts: 3,
    files: [{ name: FILES, mode: "read" }],
    // One item (`1`): its outcome reaches `onSucceeded` as `library.hash`'s do.
    batch: { items: (p) => p.items, restrict: (p, items) => ({ ...p, items: [...items] }) },
    prepare: (ctx: PrepareCtx<LibraryHashParams>) =>
      Effect.gen(function* () {
        if (!isHost(ctx.host)) return yield* Effect.fail(noHost(ctx.job.id));
        const host = ctx.host;
        yield* Effect.tryPromise({
          try: async () => {
            const fh = await ctx.open(FILES, "w");
            try {
              await fh.writeFile(fileLine(host));
            } finally {
              await fh.close();
            }
          },
          catch: toFinError,
        });
      }),
    onSucceeded: (ctx) =>
      Effect.gen(function* () {
        if (!isHost(ctx.host)) return;
        const o = ctx.items.get("1");
        const hash = o !== undefined && "value" in o && typeof o.value === "string" && HASH.test(o.value) ? o.value : undefined;
        if (hash === undefined) return;
        const settled = yield* deps.settle(ctx.host, hash, ctx.job.id);
        return { hash, settled };
      }),
  };
}
