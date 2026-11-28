// A project's device tag in a task (spec 4 §4.9.1, §4.9.7 question 11): every id a project
// mints is `<kind><n>_<tag>` (`t3_k7q2`), genesis ids (`t1`, `t2`, `tl1`) stay bare, and the tag
// is random per project. A task names a minted id as `t3_<tag>`; the runner learns each
// project's tag from a dry-run commit and substitutes it. The rules are in `setup.ts`'s module
// docs; this module holds the pieces.
import { randomUUID } from "node:crypto";
import { SCHEMA_VERSION } from "../../core-types/src/generated/index.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { type ServerRef, type Session, localSession } from "./server.ts";

/** What a task writes where a project's tag goes. */
export const TAG = "<tag>";

/** A `<tag>` the substitution cannot reach (an object key): a task error (`EVAL_TASK_ERROR`), not infra. */
export class TagTaskError extends Error {
  readonly code = "EVAL_TASK_ERROR";
  constructor(message: string) {
    super(message);
    this.name = "TagTaskError";
  }
}

/** Whether `<tag>` appears anywhere in `task` (setup, oracle, checks, brief, keys). */
export const usesTag = (task: unknown): boolean => JSON.stringify(task).includes(TAG);

/** `v` with `<tag>` replaced by `tag` in every string value (object keys are left as they are). */
export function withTag<T>(v: T, tag: string): T {
  const walk = (x: unknown): unknown => {
    if (typeof x === "string") return x.replaceAll(TAG, tag);
    if (Array.isArray(x)) return x.map(walk);
    if (x === null || typeof x !== "object") return x;
    return Object.fromEntries(Object.entries(x).map(([k, y]) => [k, walk(y)]));
  };
  return walk(v) as T;
}

/** Where a `<tag>` is left in `v` (a JSON path), or `undefined`. */
export function leftoverTag(v: unknown, path = "$"): string | undefined {
  if (typeof v === "string") return v.includes(TAG) ? path : undefined;
  if (v === null || typeof v !== "object") return undefined;
  for (const [k, x] of Object.entries(v)) {
    const at = Array.isArray(v) ? `${path}[${k}]` : `${path}.${k}`;
    if (k.includes(TAG)) return at;
    const found = leftoverTag(x, at);
    if (found !== undefined) return found;
  }
  return undefined;
}

/** `task` with the key's `tag` in every string, or `TagTaskError` when a `<tag>` is left. */
export function resolveTask(task: EvalTask, tag: string): EvalTask {
  const resolved = withTag(task, tag);
  const left = leftoverTag(resolved);
  if (left !== undefined) throw new TagTaskError(`${task.id}: a ${TAG} is left at ${left}: it goes only in string values`);
  return resolved;
}

const escape = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** A whole minted id under `tag`: `<kind><n>_<tag>`. */
const mintedUnder = (tag: string): RegExp => new RegExp(`^([a-z]+\\d+)_${escape(tag)}$`);
/** A whole minted id under any tag. */
const MINTED = /^[a-z]+\d+_[a-z0-9]+$/;

/**
 * `snapshot` with each id minted under `from` renamed to `to`: whole strings and object keys
 * matching `<kind><n>_<from>` only, never other text (a name, a path, a word ending `_<from>`).
 */
export function retag<T>(snapshot: T, from: string, to: string): T {
  if (from === to) return snapshot;
  const re = mintedUnder(from);
  const one = (s: string): string => {
    const m = re.exec(s);
    return m === null ? s : `${m[1]}_${to}`;
  };
  const walk = (x: unknown): unknown => {
    if (typeof x === "string") return one(x);
    if (Array.isArray(x)) return x.map(walk);
    if (x === null || typeof x !== "object") return x;
    return Object.fromEntries(Object.entries(x).map(([k, y]) => [one(k), walk(y)]));
  };
  return walk(snapshot) as T;
}

/**
 * Why `ids` (a project's, `snapshotIds`) do not show `tag`, or `undefined`: some id is minted
 * (`<kind><n>_<t>`) and none under `tag`. A project that minted nothing has nothing to show.
 */
export function tagProblem(ids: Iterable<string>, tag: string, what: string): string | undefined {
  const minted = [...ids].filter((id) => MINTED.test(id));
  if (minted.length === 0 || minted.some((id) => mintedUnder(tag).test(id))) return undefined;
  return `${what}: no minted id carries the learnt tag ${tag} (${minted.slice(0, 4).join(", ")})`;
}

/** The tag of a minted id: the text after its last `_`. */
export function tagOf(id: unknown): string | undefined {
  if (typeof id !== "string") return undefined;
  const at = id.lastIndexOf("_");
  const tag = id.slice(at + 1);
  return at > 0 && /^[a-z0-9]+$/.test(tag) ? tag : undefined;
}

/** The `server.hello` capability of a server that plans `tx.commit {dryRun: true}` (`@finisher/contracts`). */
const DRY_RUN_CAPABILITY = "tx.commit.dryRun";

/**
 * The tag `projectId` mints under: a `tx.commit {dryRun: true}` (nothing kept) of one
 * `track.add` bound to `$x` on the genesis timeline, read off `bindings.$x`. Sent only on a
 * connection whose server announced the dry run (an older server ignores `dryRun` and would
 * commit the probe), on that same connection.
 */
export async function learnTag(server: ServerRef, projectId: string): Promise<string> {
  return localSession(server, (s) => learnTagOn(s, projectId));
}

/** [`learnTag`] on one proved connection `s`. */
export async function learnTagOn(s: Session, projectId: string): Promise<string> {
  if (!Array.isArray(s.capabilities) || !s.capabilities.includes(DRY_RUN_CAPABILITY)) throw new Error(`the eval server does not announce ${DRY_RUN_CAPABILITY} (an older finisherd): start the run again on a current build`);
  const snap = await s.call<{ rev: number; generation: unknown }>("snapshot.get", { projectId, branch: "main" });
  const tx = { txId: `eval-tag-${randomUUID()}`, author: "eval", branch: "main", baseRev: snap.rev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "track.add", id: "$x", timeline: "tl1", kind: "audio" }] };
  const planned = await s.call<{ bindings?: Record<string, unknown> }>("tx.commit", { projectId, tx, generation: snap.generation, dryRun: true });
  const tag = tagOf(planned.bindings?.$x);
  if (tag === undefined) throw new Error(`the dry run bound $x to ${JSON.stringify(planned.bindings?.$x)}, not a tagged id`);
  return tag;
}
