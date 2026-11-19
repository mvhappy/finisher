// `agent.note` (plan 7G Task 7, Decision 17; spec 7 §11.2): a session's own note. The server
// writes `workspace/<session>/notes/<seq>.md` itself (so a `plan` session, which cannot write,
// can note) and appends a `note` node (payload `{text}`) to the session's active run, or to its
// latest run when it is idle (a node belongs to a run: `nodes.runId` is not null, and Decision 20
// leaves the one agent migration to the placements). The answer is `{node, file}`; `file` is
// relative to the project folder.
//
// - **Session principals only:** a person (or any credential that is no session's) is
//   `SCOPE_DENIED {reason: noSession}`; the scope rule's `kinds` says the same before the handler.
// - **The file stays in the workspace:** the notes folder is made one segment at a time from the
//   project folder, each `lstat`ed (a link or file the agent planted at a segment is
//   `PATH_NOT_ALLOWED`, never followed), and the file is created exclusively (`wx`: no link at
//   its name is followed, a file already there is stepped over by the next number, never
//   overwritten). The residual: the agent can swap a segment for a link between the check and the
//   open, as for any path-based write; the file is then the agent's own to write anyway.
// - **Not keyed:** a note is no project write; `--idem-key` is the flag guard's `USAGE`.
// - `SessionNotes` reads the notes of a session for `agent.context` (the count and the newest).
import { open, unlink } from "node:fs/promises";
import { join } from "node:path";
import { type AgentNotePayload, type AgentNoteSuccess, NOTE_MAX_BYTES, type Node, type Principal } from "@finisher/contracts";
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../control/db.ts";
import { attempt, finError } from "../errors.ts";
import { mkdirSafe } from "../jobs/fsafe.ts";
import { type NodeRow, toNode } from "./store-rows.ts";
import type { Appended, AgentStore, NewNode } from "./store.ts";

export interface NoteDeps {
  readonly store: AgentStore;
  /** The project's folder (the registry's), `undefined` when the project is not open here. */
  readonly dirOf: (projectId: string) => string | undefined;
  /** The runtime's append: the node is stored and published to `agent.watch`. */
  readonly append: (n: NewNode) => Promise<Appended>;
}

/** The notes of a session, newest first (the `nodes` table; `kind = 'note'`). */
export class SessionNotes {
  readonly #count: StatementSync;
  readonly #newest: StatementSync;

  constructor(cs: ControlStore) {
    this.#count = cs.db.prepare("SELECT COUNT(*) AS n FROM nodes WHERE sessionId = ? AND kind = 'note'");
    this.#newest = cs.db.prepare(
      "SELECT id, runId, sessionId, seq, kind, providerId, callId, payload, blobRef, createdAt, rolledBack FROM nodes WHERE sessionId = ? AND kind = 'note' ORDER BY seq DESC LIMIT ?",
    );
  }

  count(sessionId: string): number {
    return Number((this.#count.get(sessionId) as { n: number }).n);
  }

  /** The `n` newest notes. */
  newest(sessionId: string, n: number): Node[] {
    return (this.#newest.all(sessionId, n) as unknown as NodeRow[]).map(toNode);
  }
}

const code = (e: unknown): unknown => (e as { code?: unknown }).code;

const noSession = () => finError("SCOPE_DENIED", "a note is a session's own", { tag: "agent.note", scopes: [], principal: "person", reason: "noSession" }, "Run fin note from inside an agent session.");

const tooLong = (bytes: number) =>
  finError("INVALID_REQUEST", `a note is at most ${NOTE_MAX_BYTES} bytes`, { field: "text", bytes, max: NOTE_MAX_BYTES }, "keep the note short: a workspace file is the place for a long one; run fin note again with less text");

const empty = () => finError("INVALID_REQUEST", "a note has no text", { field: "text", bytes: 0, max: NOTE_MAX_BYTES }, "run fin note with the text to keep, or - to read it from stdin");

const outside = (path: string) => finError("PATH_NOT_ALLOWED", "the session's notes folder is not a plain folder of its workspace", { path, reason: "workspaceLink" }, "remove the link or file the session planted at workspace/<session>/notes and run fin note again");

/** The note's file: `<rel>/NNNN.md`, the first free number from `from`; created exclusively. */
async function writeFile(dir: string, rel: string, from: number, text: string): Promise<string> {
  for (let seq = from; ; seq++) {
    const name = `${String(seq).padStart(4, "0")}.md`;
    try {
      const f = await open(join(dir, name), "wx", 0o600);
      try {
        await f.writeFile(text, "utf8");
      } finally {
        await f.close();
      }
      return `${rel}/${name}`;
    } catch (e) {
      if (code(e) !== "EEXIST") throw e;
    }
  }
}

/** `agent.note` for `p`. */
export function agentNote(deps: NoteDeps, p: Principal, req: AgentNotePayload) {
  return attempt(async (): Promise<AgentNoteSuccess> => {
    const s = p.kind === "agent" ? deps.store.get(p.id) : undefined;
    if (s === undefined) throw noSession();
    const bytes = Buffer.byteLength(req.text, "utf8");
    if (bytes === 0) throw empty();
    if (bytes > NOTE_MAX_BYTES) throw tooLong(bytes);
    const root = deps.dirOf(s.projectId);
    if (root === undefined) throw finError("PROJECT_NOT_FOUND", "the session's project is not open on this server", { projectId: s.projectId });
    const runId = deps.store.activeRun(s.id) ?? deps.store.runs(s.id).at(-1)?.id;
    if (runId === undefined) throw finError("INVALID_REQUEST", "the session has no run yet: a note is a node of a run", { field: "session", reason: "noRun" }, "write the note once the session has started a run");
    const rel = `workspace/${s.id}/notes`;
    let dir: string;
    try {
      dir = await mkdirSafe(root, rel);
    } catch (e) {
      throw code(e) === "JOB_FAILED" ? outside(rel) : e;
    }
    const file = await writeFile(dir, rel, deps.store.notes.count(s.id) + 1, req.text);
    try {
      const { node } = await deps.append({ sessionId: s.id, runId, kind: "note", payload: { text: req.text } });
      return { node: node.id, file };
    } catch (e) {
      await unlink(join(root, file)).catch(() => {});
      throw e;
    }
  });
}
