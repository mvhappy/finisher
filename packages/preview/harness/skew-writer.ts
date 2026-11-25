// The other writer of the skew rows (#317, arch D49): runner side, the package's own wire client
// (`ws-client.ts`) over Node's WebSocket on a ticketed socket, as a client one model step ahead
// (S2, S3) or a current client outside a refused session (S3, S1) would write. It commits txs at
// the schema version it is told (the synthetic one, `skew.probe` included), reading the head's
// rev and generation itself; no newer `fin` is built for the rows.
import type { CommittedTx } from "@finisher/core-types";
import { connect, type WebSocketConstructor } from "../src/rpc/ws-client.ts";
import type { RunningHarness } from "./fixtures.ts";
import type { Generation } from "./project.ts";

const BRANCH = "main";

/** A coded refusal as the writer saw it. */
export interface Refusal {
  readonly code: string;
  readonly message: string;
  readonly details?: unknown;
}

export interface Writer {
  /** `main`'s head as the server holds it (`snapshot.get`, read as raw JSON: nothing decodes it). */
  head(projectId: string): Promise<{ rev: number; generation: Generation; project: Record<string, unknown> }>;
  /** Commits `ops` at `schemaVersion` against the head; the record, or the refusal. */
  attempt(projectId: string, schemaVersion: number, ops: readonly unknown[]): Promise<{ record: CommittedTx } | { error: Refusal }>;
  /** `attempt`, throwing a refusal. */
  commit(projectId: string, schemaVersion: number, ops: readonly unknown[]): Promise<CommittedTx>;
  close(): void;
}

export function openWriter(h: RunningHarness): Writer {
  const client = connect({
    url: `${h.origin.replace(/^http/, "ws")}/rpc`,
    ticket: () => h.ticket(),
    WebSocket: globalThis.WebSocket as unknown as WebSocketConstructor,
    callTimeoutMs: 120_000,
  });
  const head: Writer["head"] = async (projectId) => {
    const s = await client.snapshotGet({ projectId, branch: BRANCH });
    return { rev: s.rev, generation: s.generation as Generation, project: s.project as Record<string, unknown> };
  };
  const attempt: Writer["attempt"] = async (projectId, schemaVersion, ops) => {
    const at = await head(projectId);
    const tx = { txId: crypto.randomUUID(), author: "skew-writer", branch: BRANCH, baseRev: at.rev, schemaVersion, ops };
    try {
      return { record: await client.txCommit({ projectId, tx: tx as never, generation: at.generation }) };
    } catch (e) {
      const c = e as { code?: unknown; message?: unknown; details?: unknown };
      if (typeof c?.code !== "string") throw e;
      return { error: { code: c.code, message: String(c.message ?? ""), details: c.details } };
    }
  };
  return {
    head,
    attempt,
    async commit(projectId, schemaVersion, ops) {
      const r = await attempt(projectId, schemaVersion, ops);
      if ("error" in r) throw new Error(`the writer's tx.commit at model ${schemaVersion} was refused: ${r.error.code} ${r.error.message} ${JSON.stringify(r.error.details ?? {})}`);
      return r.record;
    },
    close: () => client.close(),
  };
}
