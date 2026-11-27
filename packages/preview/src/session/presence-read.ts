/**
 * `Presence`'s reader (#321, arch D50, plan Task 9): a `presence.subscribe` item as the wire
 * carries it (contracts `PresenceStateView`, encoded: `presence`, `seen`, `speed`, `subjectId`,
 * `session`) to what the client keeps of a sender, and that to the `others()` row an editor reads.
 * Lenient as every reader is (arch D39): an unknown `type` is skipped, unknown fields are dropped,
 * a malformed field is left out rather than the item refused, and a selected `kind` this client
 * does not know is skipped (its ids, known or not, are kept: the receiver may be behind).
 */
import type { ClientSelected } from "@finisher/contracts";
import type { Generation } from "@finisher/core-types";
import { sameGeneration } from "./pending-errors.ts";

export { sameGeneration };

/** The contracts' bounds this client keeps (`PRESENCE_*`), and its own send rate and the core's overlay cap. */
export const PRESENCE_LIMITS = { refreshMs: 4_000, ttlMs: 10_000, dragOpsMax: 16, selectionMax: 64, rateMax: 16, publishPerS: 20, overlaysMax: 8 } as const;

/** A selected entity's kind (contracts `ClientSelected`; a type-only import: no Effect is loaded). */
export type SelectedKind = (typeof ClientSelected.Type)["kind"];
/** Every `SelectedKind`, once: a test holds it equal to the contract's literals. */
/**
 * The contract's `ClientId` (`client-context.ts`): 1 to 128 characters, none a space, `<`, `>`, a
 * control or a format character. The contract refuses a whole update over one bad id, so the
 * setters check here first (`presence.test.ts` holds the two together).
 */
const CLIENT_ID = /^[^\s<>\p{Cc}\p{Cf}]+$/u;
/** Lengths as the contract counts them: UTF-16 units (`String#length`), not code points. */
export const isClientId = (id: string): boolean => id.length >= 1 && id.length <= 128 && CLIENT_ID.test(id);

export const SELECTED_KINDS: ReadonlySet<string> = new Set(["item", "track", "asset", "marker", "transition"] satisfies SelectedKind[]);

export interface PresenceSenderRef {
  readonly kind: string;
  readonly id: string;
  /** The person (arch D53). */
  readonly subject?: string;
  /** An agent's session (server-authored). */
  readonly sessionId?: string;
}

/** What the client keeps of one sender (by `connection`). */
export interface Entry {
  readonly sender: PresenceSenderRef;
  readonly connection: string;
  readonly branch: string;
  /** When the server took the state, on this receiver's clock (`now - age`). */
  readonly heardAt: number;
  readonly at?: { readonly generation: Generation; readonly rev: number };
  readonly timeline?: string;
  readonly playhead?: { readonly time: string; readonly rate?: number };
  readonly selection?: ReadonlyArray<{ readonly kind: string; readonly id: string }>;
  readonly selectionTotal?: number;
  readonly focus?: { readonly items?: readonly string[]; readonly timeline?: string };
  /** The drag's ops as JSON, when they are well formed. */
  readonly drag?: { readonly json: string };
  /** When the sender's current drag began, on this receiver's clock: its place in the drawing order. */
  readonly dragSince?: number;
}

/** A sender as `Presence.others()` lists it. */
export interface PresenceOther {
  readonly sender: PresenceSenderRef;
  readonly connection: string;
  /** The branch's id. */
  readonly branch: string;
  /** On this client's branch. */
  readonly sameBranch: boolean;
  /** On another generation than this client's handle: nothing of its state is shown. */
  readonly stale: boolean;
  readonly timeline?: string;
  /** `at`: when the server took it, on this receiver's clock (ms); `timeAt(now)` in seconds. */
  readonly playhead?: { readonly time: string; readonly playing: boolean; readonly rate: number; readonly at: number; timeAt(now: number): number };
  readonly selection?: ReadonlyArray<{ readonly kind: string; readonly id: string }>;
  /** How many were selected, when more than were sent. */
  readonly selectionTotal?: number;
  /** An agent's: the items its latest commit changed and their timeline. */
  readonly focus?: { readonly items?: readonly string[]; readonly timeline?: string };
  /** The sender's drag: drawn here, waiting for this client's rev, or not drawn (another branch, generation, a refusal, the cap). */
  readonly drag?: "drawn" | "waiting" | "notDrawn";
}

type Obj = Record<string, unknown>;
const obj = (v: unknown): Obj | undefined => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Obj) : undefined);
const str = (v: unknown): string | undefined => (typeof v === "string" ? v : undefined);
const num = (v: unknown): number | undefined => (typeof v === "number" && Number.isFinite(v) ? v : undefined);

function senderOf(v: unknown): PresenceSenderRef | undefined {
  const s = obj(v);
  const kind = str(s?.kind);
  const id = str(s?.id);
  if (kind === undefined || id === undefined) return undefined;
  const subject = str(s!.subjectId);
  const sessionId = str(s!.session);
  return { kind, id, ...(subject === undefined ? {} : { subject }), ...(sessionId === undefined ? {} : { sessionId }) };
}

function atOf(v: unknown): Entry["at"] {
  const a = obj(v);
  const g = obj(a?.generation);
  const rev = num(a?.rev);
  const incarnation = str(g?.incarnation);
  const n = num(g?.n);
  return rev === undefined || incarnation === undefined || n === undefined ? undefined : { generation: { incarnation, n } as Generation, rev };
}

function dragOf(v: unknown): Entry["drag"] {
  const ops = obj(v)?.ops;
  if (!Array.isArray(ops) || ops.length === 0 || ops.length > PRESENCE_LIMITS.dragOpsMax) return undefined;
  if (!ops.every((op) => typeof obj(op)?.op === "string")) return undefined;
  return { json: JSON.stringify(ops) };
}

/** The state's fields this client reads, each one left out when malformed. */
function stateOf(p: Obj): Omit<Entry, "sender" | "connection" | "branch" | "heardAt" | "dragSince"> {
  const out: { -readonly [K in keyof Entry]?: Entry[K] } = {};
  const at = atOf(p.seen);
  if (at !== undefined) out.at = at;
  const timeline = str(p.timeline);
  if (timeline !== undefined) out.timeline = timeline;
  const ph = obj(p.playhead);
  const time = str(ph?.time);
  if (time !== undefined) {
    const rate = num(ph!.speed);
    out.playhead = rate === undefined || rate === 0 ? { time } : { time, rate };
  }
  if (Array.isArray(p.selection)) {
    out.selection = p.selection.flatMap((s) => {
      const kind = str(obj(s)?.kind);
      const id = str(obj(s)?.id);
      return kind !== undefined && id !== undefined && SELECTED_KINDS.has(kind) ? [{ kind, id }] : [];
    });
  }
  const total = num(p.selectionTotal);
  if (total !== undefined) out.selectionTotal = total;
  const f = obj(p.focus);
  if (f !== undefined) {
    const items = Array.isArray(f.items) ? f.items.filter((i): i is string => typeof i === "string") : undefined;
    const tl = str(f.timeline);
    out.focus = { ...(items === undefined ? {} : { items }), ...(tl === undefined ? {} : { timeline: tl }) };
  }
  const drag = dragOf(p.drag);
  if (drag !== undefined) out.drag = drag;
  return out;
}

export type Read = { readonly left: true; readonly connection: string } | { readonly left: false; readonly entry: Entry };

/** `raw` read at `now` against what is held (`entries`, for a drag's start); `undefined`: skip it. */
export function readItem(raw: unknown, now: number, entries: ReadonlyMap<string, Entry>): Read | undefined {
  const item = obj(raw);
  const connection = str(item?.connection);
  if (item === undefined || connection === undefined) return undefined;
  if (item.type === "left") return { left: true, connection };
  if (item.type !== "state") return undefined;
  const sender = senderOf(item.sender);
  const branch = str(item.branch);
  if (sender === undefined || branch === undefined) return undefined;
  const heardAt = now - Math.max(0, num(item.age) ?? 0);
  const state = stateOf(obj(item.presence) ?? {});
  const prev = entries.get(connection);
  const dragSince = state.drag === undefined ? undefined : prev?.drag !== undefined && prev.dragSince !== undefined ? prev.dragSince : heardAt;
  return { left: false, entry: { sender, connection, branch, heardAt, ...state, ...(dragSince === undefined ? {} : { dragSince }) } };
}

/** `e` as `others()` lists it, against the handle now (`rev`, `generation` JSON) and whether its drag is drawn. */
export function otherOf(e: Entry, handle: { readonly rev: number; readonly generation: string | undefined } | undefined, branchId: string, drawn: boolean): PresenceOther {
  const gen = handle?.generation === undefined ? undefined : (JSON.parse(handle.generation) as Generation);
  const stale = e.at !== undefined && gen !== undefined && !sameGeneration(e.at.generation, gen);
  const sameBranch = e.branch === branchId;
  const base = { sender: e.sender, connection: e.connection, branch: e.branch, sameBranch, stale };
  if (stale) return e.drag === undefined ? base : { ...base, drag: "notDrawn" };
  const waiting = sameBranch && e.at !== undefined && handle !== undefined && handle.rev < e.at.rev;
  const out: { -readonly [K in keyof PresenceOther]?: PresenceOther[K] } = { ...base };
  if (e.timeline !== undefined) out.timeline = e.timeline;
  if (e.playhead !== undefined) {
    const { time, rate } = e.playhead;
    const at = e.heardAt;
    const start = seconds(time);
    out.playhead = { time, playing: rate !== undefined, rate: rate ?? 0, at, timeAt: (now) => start + ((rate ?? 0) * (now - at)) / 1000 };
  }
  if (e.selection !== undefined) out.selection = e.selection;
  if (e.selectionTotal !== undefined) out.selectionTotal = e.selectionTotal;
  if (e.focus !== undefined) out.focus = e.focus;
  if (e.drag !== undefined) out.drag = drawn ? "drawn" : waiting ? "waiting" : "notDrawn";
  return out as PresenceOther;
}

/** A time's seconds (`"3/2"` → 1.5). */
export const seconds = (t: string): number => {
  const [n, d = "1"] = t.split("/");
  return Number(n) / Number(d);
};
