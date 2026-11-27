// The client-path run's `presence` step, page side (#321, arch D50 plan Task 9): a `Presence` on
// the run's own session and wire client. The spec opens a second page of the harness for the
// other person (it runs `connect`, `open` and `subscribe` on its own run) and asserts what each
// page reports; `client-path.ts` lends this module the run's parts. Test tooling, never shipped.
import type { WireClient } from "./rpc/ws-client.ts";
import { Presence, type PlayheadInput, type PresenceHandle, type PresenceOther, type SelectedRef } from "./session/presence.ts";
import type { PreviewSession } from "./session/snapshot.ts";

/** What the step reads of the run's wasm session (the shipped `Session` has it). */
interface PresenceSession extends PresenceHandle {
  frameHash(timeline: string, t: string): string;
  stateHash(): string;
  speculativeHash(): string;
}

/** A row of `others()` as it crosses `page.evaluate`: the playhead's `timeAt` read now. */
export type PresenceRow = Omit<PresenceOther, "playhead"> & {
  readonly playhead?: Omit<NonNullable<PresenceOther["playhead"]>, "timeAt"> & { readonly timeNow: number };
};

export interface PresenceFrame {
  readonly rev: number;
  /** The plan hash at the asked time: what frames draw, overlays included. */
  readonly frameHash: string;
  readonly stateHash: string;
  readonly speculativeHash: string;
}

export interface PresencePage {
  /** Starts the run's `Presence` (once). */
  presenceStart(): Promise<void>;
  presenceDrag(ops: readonly unknown[] | null): Promise<void>;
  presencePlayhead(p: PlayheadInput | null): Promise<void>;
  presenceSelection(items: readonly SelectedRef[] | null): Promise<void>;
  presenceOthers(): Promise<PresenceRow[]>;
  presenceFrame(t: string): Promise<PresenceFrame>;
}

/** The run as `client-path.ts` keeps it. */
interface RunLike {
  readonly client: WireClient;
  readonly session?: unknown;
  readonly projectId?: string;
  readonly timeline?: string;
}

let presence: Presence<PresenceSession> | undefined;

function partsOf(r: RunLike | undefined): { client: WireClient; session: PreviewSession<PresenceSession>; projectId: string; timeline: string } {
  if (r?.session === undefined || r.projectId === undefined || r.timeline === undefined) throw new Error("the presence step needs the run's session: run the earlier steps first");
  return { client: r.client, session: r.session as PreviewSession<PresenceSession>, projectId: r.projectId, timeline: r.timeline };
}

function started(): Presence<PresenceSession> {
  if (presence === undefined) throw new Error("presenceStart first");
  return presence;
}

const rowOf = (o: PresenceOther, now: number): PresenceRow => {
  const { playhead, ...rest } = o;
  if (playhead === undefined) return rest;
  const { timeAt, ...at } = playhead;
  return { ...rest, playhead: { ...at, timeNow: timeAt(now) } };
};

/** The step's page functions over the run `run()` gives (read afresh on each call). */
export function presencePage(run: () => RunLike | undefined): PresencePage {
  return {
    presenceStart: async () => {
      if (presence !== undefined) return;
      const r = partsOf(run());
      presence = Presence.start({ rpc: r.client, projectId: r.projectId, branch: "main", session: r.session });
    },
    presenceDrag: async (ops) => started().drag(ops),
    presencePlayhead: async (p) => started().setPlayhead(p),
    presenceSelection: async (items) => started().setSelection(items),
    presenceOthers: async () => {
      const now = performance.now();
      return started()
        .others()
        .map((o) => rowOf(o, now));
    },
    presenceFrame: async (t) => {
      const r = partsOf(run());
      const h = r.session.current();
      return { rev: h.rev, frameHash: h.frameHash(r.timeline, t), stateHash: h.stateHash(), speculativeHash: h.speculativeHash() };
    },
  };
}

/** Ends the step's `Presence` (the run's close): its overlays go and its state is cleared. */
export async function presenceClose(): Promise<void> {
  const p = presence;
  presence = undefined;
  await p?.close();
}
