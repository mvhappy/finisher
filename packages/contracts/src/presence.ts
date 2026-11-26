// The presence channel (arch D50, #321; control-plane §9): state that is not history. A client
// publishes where its person is (`presence.update`) and reads where everyone else is
// (`presence.subscribe`), per project. Nothing of it is stored: the server keeps one latest state
// per connection in memory, for 10 s after its last update, and drops it when the connection
// closes. Its RPCs and rules are in `rpc/presence.ts`.
//
// A state (open: unknown fields are tolerated and dropped, arch D39):
// - `at`: the sender's committed position (`{generation, rev}`), required with a drag. A receiver
//   on another generation lists the sender as stale and shows nothing of its state; a drag is
//   drawn only once the receiver's own rev is at least `at.rev`.
// - `timeline`, `playhead` (a timeline time; `rate` while playing, absent when paused, so a
//   receiver extrapolates and a sender publishes on play, pause, seek and rate change only) and
//   `selection` (committed ids, at most 64; `selectionTotal` when there were more): readers of the
//   sender's branch see them (owner, 2026-11-23/24), read-only viewers publish them too.
// - `drag`: the ops a drag would commit (at most 16, each a JSON object with an `op` name; readers
//   apply them in their own core, never the server), on `drag.branch`, which is the update's
//   `branch`. A drag is a prospective write: it needs `project.write` on a branch the caller may
//   write.
// - `focus`: server-authored (an agent's, Task 8); a client's is dropped.
// An empty state clears the sender's entry (`left`).
import { Schema } from "effect";
import { ClientId, ClientSelected, ClientTime } from "./client-context.ts";
import { open, otherTyped } from "./agent-nodes.ts";
import { stored } from "./generated/schemas.ts";

/** The encoded state's size at most, in bytes of JSON. */
export const PRESENCE_STATE_MAX_BYTES = 16 * 1024;
/** The ops of one drag at most. */
export const PRESENCE_DRAG_OPS_MAX = 16;
/** The ids of one selection at most; `selectionTotal` counts them all. */
export const PRESENCE_SELECTION_MAX = 64;
/** The items one `focus` names at most. */
export const PRESENCE_FOCUS_MAX = 16;
/** The playback rate's magnitude at most (`0 < |rate| <= 16`). */
export const PRESENCE_RATE_MAX = 16;
/** Updates accepted per connection per second (more are `{accepted: false, reason: "rate"}`). */
export const PRESENCE_UPDATES_PER_S = 30;
/** Sends per sender to one subscriber per second at most (later states replace queued ones). */
export const PRESENCE_SENDS_PER_S = 20;
/** A state expires this long after its last update. */
export const PRESENCE_TTL_MS = 10_000;
/** How often a client refreshes a state that is not empty. */
export const PRESENCE_REFRESH_MS = 4_000;
/** Senders tracked per project at most (one more is `{accepted: false, reason: "full"}`). */
export const PRESENCE_SENDERS_MAX = 64;

const Rev = Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(Number.MAX_SAFE_INTEGER));
/** fin-store's `Generation`, as `GenerationSchema` (`rpc.ts`). */
const Generation = Schema.Struct({ incarnation: Schema.String, n: Schema.Number });

/** The sender's committed position: its branch's generation and the rev it has applied. */
export const PresenceAt = Schema.Struct({ generation: Generation, rev: Rev });

const Rate = Schema.Number.check(
  Schema.makeFilter((r: number) => Number.isFinite(r) && r !== 0 && Math.abs(r) <= PRESENCE_RATE_MAX, { expected: `a finite rate, 0 < |rate| <= ${PRESENCE_RATE_MAX}` }),
);
/** A playhead: a time on the state's `timeline`, never negative; `rate` while playing. */
export const PresencePlayhead = Schema.Struct({
  time: ClientTime.check(Schema.makeFilter((t: string) => !t.startsWith("-"), { expected: "a time that is not negative" })),
  rate: Schema.optionalKey(Rate),
});

/** One op of a drag: a JSON object with an `op` name, kept whole (the server never applies it). */
export const PresenceDragOp = Schema.StructWithRest(Schema.Struct({ op: Schema.String.check(Schema.isMinLength(1)) }), [Schema.Record(Schema.String, Schema.Unknown)]);
export const PresenceDrag = Schema.Struct({
  branch: Schema.String,
  ops: Schema.Array(PresenceDragOp).check(Schema.isMinLength(1), Schema.isMaxLength(PRESENCE_DRAG_OPS_MAX)),
});

/** What an agent is working on (server-authored): changed items and, when they share one, their timeline. */
export const PresenceFocus = Schema.Struct({
  items: Schema.optionalKey(Schema.Array(ClientId).check(Schema.isMaxLength(PRESENCE_FOCUS_MAX))),
  timeline: Schema.optionalKey(ClientId),
});

const fields = <S extends Schema.Top>(selected: S) =>
  ({
    at: Schema.optionalKey(PresenceAt),
    timeline: Schema.optionalKey(ClientId),
    playhead: Schema.optionalKey(PresencePlayhead),
    selection: Schema.optionalKey(Schema.Array(selected).check(Schema.isMaxLength(PRESENCE_SELECTION_MAX))),
    selectionTotal: Schema.optionalKey(Rev),
    focus: Schema.optionalKey(PresenceFocus),
    drag: Schema.optionalKey(PresenceDrag),
  }) as const;

type StateShape = {
  readonly at?: unknown;
  readonly timeline?: unknown;
  readonly playhead?: unknown;
  readonly selection?: ReadonlyArray<unknown>;
  readonly selectionTotal?: number;
  readonly drag?: unknown;
};

/** Why a state is malformed beyond its fields' own checks; `undefined`: well formed. */
export function presenceStateProblem(s: StateShape): string | undefined {
  if (s.playhead !== undefined && s.timeline === undefined) return "a playhead needs its timeline";
  if (s.drag !== undefined && s.at === undefined) return "a drag needs `at`, the committed position its ops name";
  if (s.selectionTotal !== undefined && (s.selection === undefined || s.selectionTotal < s.selection.length)) return "selectionTotal counts at least the selection sent";
  if (new TextEncoder().encode(JSON.stringify(s)).length > PRESENCE_STATE_MAX_BYTES) return `the state is larger than ${PRESENCE_STATE_MAX_BYTES} bytes`;
  return undefined;
}

const stateCheck = Schema.makeFilter((s: StateShape) => presenceStateProblem(s) ?? true, { expected: "a well-formed presence state" });

/** A state as a client sends it (closed lists, all bounds). */
export const PresenceState = Schema.Struct(fields(ClientSelected)).check(stateCheck);
export type PresenceState = typeof PresenceState.Type;

/**
 * A state as readers decode it (D39): none of the writer's bounds (a newer server may widen one;
 * an older reader must not then refuse the whole item), unknown fields dropped, a selection's
 * `kind` open (a reader skips one it does not know). On the wire (#571: a key has one type) the
 * revision read is `seen` (`at` is a time) and the playhead's `rate` is `speed` (`rate` is a
 * frame rate).
 */
export const PresenceStateView = Schema.Struct({
  at: Schema.optionalKey(PresenceAt),
  timeline: Schema.optionalKey(Schema.String),
  playhead: Schema.optionalKey(Schema.Struct({ time: Schema.String, rate: Schema.optionalKey(Schema.Number) }).pipe(Schema.encodeKeys({ rate: "speed" }))),
  selection: Schema.optionalKey(Schema.Array(Schema.Struct({ kind: open(ClientSelected.fields.kind), id: Schema.String }))),
  selectionTotal: Schema.optionalKey(Schema.Number),
  focus: Schema.optionalKey(Schema.Struct({ items: Schema.optionalKey(Schema.Array(Schema.String)), timeline: Schema.optionalKey(Schema.String) })),
  /** The drag's ops as sent, kept whole: fin-core's `Op`s, a stored type (#740). */
  drag: Schema.optionalKey(Schema.Struct({ branch: Schema.String, ops: Schema.Array(stored<{ readonly [k: string]: unknown }>("Op")) })),
}).pipe(Schema.encodeKeys({ at: "seen" }));
export type PresenceStateView = typeof PresenceStateView.Type;

/**
 * `presence.update`: the caller's state on `branch` (a name, an id or `name#id`; a drag's
 * `drag.branch` is the same reference). An empty state clears it.
 */
export const PresenceUpdatePayload = Schema.Struct({ projectId: Schema.String, branch: Schema.String, state: PresenceState }).check(
  Schema.makeFilter((p: { readonly branch: string; readonly state: { readonly drag?: { readonly branch: string } } }) => p.state.drag === undefined || p.state.drag.branch === p.branch, {
    expected: "a drag on the update's own branch (drag.branch equal to branch)",
  }),
);
export type PresenceUpdatePayload = typeof PresenceUpdatePayload.Type;

/** Why an update was not taken; open (D39): `rate`, `full`, `serverAuthored` today. Never queued. */
export const PresenceUpdateSuccess = Schema.Struct({ accepted: Schema.Boolean, reason: Schema.optionalKey(Schema.String) });
export type PresenceUpdateSuccess = typeof PresenceUpdateSuccess.Type;

export const PresenceSubscribePayload = Schema.Struct({ projectId: Schema.String });

/**
 * Who sent a state: the principal's kind and id, its person (`subject`, arch D53; `subjectId` on
 * the wire, #571: `subject` is what a review or approval is about), and the session of an agent
 * (server-authored; `session` on the wire, #571).
 */
export const PresenceSender = Schema.Struct({
  kind: Schema.String,
  id: Schema.String,
  subject: Schema.optionalKey(Schema.String),
  sessionId: Schema.optionalKey(Schema.String),
}).pipe(Schema.encodeKeys({ subject: "subjectId", sessionId: "session" }));
export type PresenceSender = typeof PresenceSender.Type;

/**
 * A sender's latest state: `connection` tells two windows of one person apart (an opaque id per
 * connection and project); `branch` is the branch id; `age` is how long the server has held the
 * state, in ms, when it was sent (a receiver anchors on its own clock, never the server's). The
 * state is `presence` on the wire (#571: `state` is a state's name).
 */
export const PresenceStateItem = Schema.Struct({
  type: Schema.Literal("state"),
  sender: PresenceSender,
  connection: Schema.String,
  branch: Schema.String,
  age: Rev,
  state: PresenceStateView,
}).pipe(Schema.encodeKeys({ state: "presence" }));
/** A sender is gone: cleared, expired or its connection closed. */
export const PresenceLeftItem = Schema.Struct({ type: Schema.Literal("left"), sender: PresenceSender, connection: Schema.String });

/** The known items: what the server writes. */
export const KnownPresenceItem = Schema.Union([PresenceStateItem, PresenceLeftItem]);
export type PresenceItem = typeof KnownPresenceItem.Type;
/** The stream's items as readers decode them (D39): the known ones, then any other `type` kept whole. */
export const PresenceItem = Schema.Union([PresenceStateItem, PresenceLeftItem, otherTyped(["state", "left"])]);
