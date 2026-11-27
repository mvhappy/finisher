// The project feature's payload and answer schemas (#230 Task 4b, Step 0): a leaf module that
// imports nothing from `rpc.ts`, `scopes.ts` or the generated index, so `rpc/project.ts` can read
// them without an initialisation cycle. `rpc.ts` re-exports them.
import type { CommittedTx, EngineEvent, Project, Tx, TxSetAside } from "@finisher/core-types";
import { Schema, SchemaTransformation } from "effect";
import { ChallengeField } from "../auth.ts";
import { CommitAnswerSchema, CommittedTxSchema, ProbeSchema, ProjectStatusViewSchema } from "../generated/schemas.ts";
import { anyObject } from "../agent-nodes.ts";
import { FinErrorDataSchema } from "../jobs.ts";
import { TxSetAsideSchema } from "../tx-set-aside.ts";

/** Narrowed `Schema.Unknown` payloads (Rust validates). A sent tx has no `via`; a stored one may. */
export type TxPayload = Omit<Tx, "via">;
export type ProjectPayload = Project;
export type CommittedTxPayload = CommittedTx;

/**
 * `idemKey`: makes a retry of this create (its answer lost) return the project it made rather
 * than `PROJECT_EXISTS`; the same key with another name or rate is `IDEM_KEY_REUSED`.
 */
export const ProjectCreatePayload = Schema.Struct({
  /** Absent (#318): the project goes into the server's first project folder, named after it. */
  dir: Schema.optional(Schema.String),
  name: Schema.String,
  rate: Schema.String,
  idemKey: Schema.optional(Schema.String),
});
/**
 * `relocate`: the project now lives in `dir` although the folder it was recorded at cannot be
 * reached (`PROJECT_ORIGINAL_UNREACHABLE` otherwise). A person's decision; never set it
 * automatically.
 */
export const ProjectOpenPayload = Schema.Struct({
  /** The project's folder, or `projectId` (arch D50, #318): exactly one of them. */
  dir: Schema.optional(Schema.String),
  projectId: Schema.optional(Schema.String),
  relocate: Schema.optional(Schema.Boolean),
  /** The console's challenge code of a relocation (5A Decision 30). */
  challenge: ChallengeField,
});
export const ProjectRefSuccess = Schema.Struct({
  projectId: Schema.String,
  rev: Schema.Number,
});

// `asset.probe`'s payload and answer (`Probe` + `placed?`) live in `workspace.ts` (7G Task 10).
export { ProbeSchema };

/**
 * What a client read a branch at: the database's `incarnation` (new after every rebuild) and
 * the branch's rewind count `n`. `snapshot.get` and `project.status` (`incarnation` plus
 * `branches[].generation`) report it.
 */
export const GenerationSchema = Schema.Struct({
  incarnation: Schema.String,
  n: Schema.Number,
});

/**
 * `generation`: the generation the client read the branch at (from `snapshot.get`). With it
 * the commit is refused with `HISTORY_REWOUND` when that history was rewound or the database
 * rebuilt since, instead of being rebased over a history the client never saw. Required since
 * protocol 2 (spec §3.6). `dryRun` (`isDryRunCommit`, `tx-commit.ts`): see `tx.commit`.
 */
const ExpectRev = Schema.optional(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))); // 7G: the head the tx was written against; another is CONFLICT {reason: headMoved}
/**
 * `seenGeneration` (arch D41, #303 Task 8): the generation the tx's own `seenRev` was read at, sent
 * by a client that keeps its own cursor (a person's `fin`); the store refuses a `seenRev` without
 * one. An `agent` or `mcp` principal's is the chain's stamp, whatever it sends.
 */
export const TxCommitPayload = Schema.Struct({ projectId: Schema.String, tx: Schema.Unknown, generation: GenerationSchema, expectRev: ExpectRev, dryRun: Schema.optional(Schema.Boolean), seenGeneration: Schema.optional(GenerationSchema) });
/** A committed record, passed through (fin-core validated it), typed as the generated `CommittedTx`. */
export { CommittedTxSchema };
/**
 * `tx.commit`'s answer, passed through, typed as the generated `CommitAnswer`: the `CommittedTx`,
 * and on a plan whose txId is already committed `deduped: true` (that commit, not a plan;
 * announced as `tx.commit.dryRun.deduped`, #617). A committed tx with `seenRev` also answers
 * `seenThrough`, the rev its author's cursor may move to (the own-records rule, arch D41, #634).
 */
export const TxCommitSuccess = CommitAnswerSchema;

export const SnapshotGetPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
});
export const SnapshotGetSuccess = Schema.Struct({
  rev: Schema.Number,
  /** The project model (`@finisher/core-types`' `Project`), an object. */
  project: anyObject,
  /** Read together with `rev`: pass it to `tx.commit` and `ops.subscribe` (required since protocol 2, NODE-8). */
  generation: GenerationSchema,
});

/** Every project-scoped storage RPC takes just the project. */
export const ProjectIdPayload = Schema.Struct({ projectId: Schema.String });
/**
 * fin-store's `ProjectStatusView`: the `ProjectStatus` with the server's font summary (`fonts`)
 * and, from `project.status`, `busy: null | { operation, sinceMs }` (generated).
 */
export const ProjectStatusSchema = ProjectStatusViewSchema;
export const ProjectTakeoverPayload = Schema.Struct({
  projectId: Schema.String,
  /** Needed on sync folders, which never take over without a person's say-so. */
  confirm: Schema.Boolean,
  /** The console's challenge code of `confirm: true` (5A Decision 30). */
  challenge: ChallengeField,
  /** The branch whose lease is taken over (U2 stage 3, spec 4 §4.9.3): an id, an active name or `<name>#<id>`; default `main`. */
  branch: Schema.optional(Schema.String),
});
export const ProjectAcknowledgeRewindPayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  /** The generation the rewind started (`warnings[].details.generation` in the status). */
  generation: Schema.Number,
});
export const ProjectAcknowledgeSalvagePayload = Schema.Struct({
  projectId: Schema.String,
  /** The kept copy's file name (`SALVAGE_INCOMPLETE` warning). */
  copy: Schema.String,
});
/** `acknowledged`: false when nothing matching was listed. */
export const AcknowledgeSuccess = Schema.Struct({ acknowledged: Schema.Boolean });

/** One `project.events` item. */
export const ProjectEventSchema = Schema.Union([
  /** The status changed (first item: the status now). */
  /** `projectStatus` on the wire (#571: `status` is a state's name). */
  Schema.Struct({ type: Schema.Literal("status"), status: ProjectStatusSchema }).pipe(Schema.encodeKeys({ status: "projectStatus" })),
  /** An import took `branch`'s revs from `fromRev` on out of its history. */
  /** Its `generation` (the count `n`) is `rewinds` on the wire (#571: `generation` is the `{incarnation, n}` object). */
  Schema.Struct({
    type: Schema.Literal("rewound"),
    branch: Schema.String,
    fromRev: Schema.Number,
    quarantined: Schema.Number,
    own: Schema.Boolean,
    generation: Schema.Number,
    incarnation: Schema.String,
  }).pipe(Schema.encodeKeys({ generation: "rewinds" })),
  /** The database was rebuilt: every rev read before may hold something else now. */
  Schema.Struct({ type: Schema.Literal("rebuilt"), incarnation: Schema.String }),
  /** A background tick, backup or compaction failed (`fatal`: the engine is gone). */
  Schema.Struct({ type: Schema.Literal("error"), error: FinErrorDataSchema, fatal: Schema.Boolean }),
  /** The subtree read-only state of `branches` changed (`branches[].readOnly` in the status). */
  Schema.Struct({ type: Schema.Literal("readOnlyChanged"), branches: Schema.Array(Schema.String) }),
]);
/**
 * fin-store's `EngineEvent` less `applied` (fed to `ops.subscribe`), `lagged` (ends subscribers)
 * and `collect` (the project's collection flag, for the journal only).
 */
export type ProjectEvent = Exclude<EngineEvent, { type: "applied" } | { type: "lagged" } | { type: "collect" }>;

export { TxSetAsideSchema };
export const TxGetPayload = Schema.Struct({ projectId: Schema.String, txId: Schema.String });
export type TxGetResult = CommittedTx | TxSetAside | null;
/**
 * `tx.get`: the `CommittedTx`, a set-aside record, or `null` when the server never saw it. On the
 * wire it is tagged (#571: a union carries a literal tag): `{kind: "committed", record}`,
 * `{kind: "setAside", setAside}` or `{kind: "unseen"}`.
 */
export const TxGetSuccess = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("committed"), record: CommittedTxSchema }),
  Schema.Struct({ kind: Schema.Literal("setAside"), setAside: TxSetAsideSchema.fields.setAside }),
  Schema.Struct({ kind: Schema.Literal("unseen") }),
]).pipe(
  Schema.decodeTo(
    Schema.declare((_u: unknown): _u is TxGetResult => true),
    SchemaTransformation.transform({
      decode: (w): TxGetResult => (w.kind === "committed" ? w.record : w.kind === "setAside" ? { setAside: w.setAside } : null),
      encode: (r: TxGetResult) =>
        r === null ? ({ kind: "unseen" } as const) : "setAside" in r ? ({ kind: "setAside", setAside: r.setAside } as const) : ({ kind: "committed", record: r } as const),
    }),
  ),
);

/**
 * `generation`: what the caller read `fromRev` at (from `snapshot.get`). When the branch was
 * rewound or the database rebuilt since, the stream ends at once with `HISTORY_REWOUND`
 * instead of continuing a history the caller never saw. Required since protocol 2.
 *
 * The items (`CommittedTx`, every rev once, in order) arrive in bounded batches (owner decision
 * D6, NODE-2): each RPC `Chunk` holds at most 256 records and about 1 MiB of JSON, far below
 * `MAX_FRAME`, and the client acknowledges each chunk (`Ack`) as for any stream. The server reads
 * the backlog and any gap a page at a time. The item type is unchanged.
 */
export const OpsSubscribePayload = Schema.Struct({
  projectId: Schema.String,
  branch: Schema.String,
  fromRev: Schema.Number,
  generation: GenerationSchema,
});
