// `agent.note` (plan 7G Task 7, Decision 17; spec 7 §11.2): a session's own note. The server
// writes `workspace/<session>/notes/<seq>.md` itself (so a `plan` session, which cannot write,
// can note) and appends a `note` node (payload `{text}`) to the session's active run, or to its
// latest run when it is idle (a node belongs to a run: `nodes.runId` is not null, and Decision 20
// leaves the one agent migration to the placements). The answer is `{node, file}`; `file` is
// relative to the project folder.
//
// - **Session principals only:** a person (or any credential that is no session's) is
//   `SCOPE_DENIED {reason: noSession}` (the scope rule has no `kinds`: that refusal would be
//   `principalKind`); a session naming another project than its own is `PROJECT_NOT_FOUND`, as
//   `agent.context` answers. A session that never had a run is `INVALID_REQUEST {reason: noRun}`.
// - **The file stays in the workspace:** the notes folder is made through fin-node's
//   `mkdirBeneath` (#396): one name at a time from the project folder's handle, each made
//   relative to its parent's open handle and opened without following a link (a link or file
//   the agent planted at a segment is `PATH_NOT_ALLOWED`; a folder it swaps for a link meanwhile
//   gets no empty folder where the link leads). The file is then created through fin-node's
//   `createBeneath` (the write twin of `readBeneath`, arch D52): its folder is reached on the open
//   handle with no link on the way beneath the project folder (Windows: beneath the session's
//   workspace, as `localFrameReader` reads) and the name is created relative to that handle, so
//   a sandboxed session that swaps `notes` for a link gets `PATH_NOT_ALLOWED` or the file in the
//   folder the handle holds, never a file where the link leads; the name is created
//   exclusively, so a file or link already there is stepped over by the next number, never
//   followed or overwritten. A failed append leaves the file (a stray note in the
//   session's own workspace is harmless; an unlink by path could follow a swapped link).
// - **Not keyed:** a note is no project write; `--idem-key` is the flag guard's `USAGE`.
// - `SessionNotes` reads the notes of a session for `agent.context` (the count and the newest).
import { realpath } from "node:fs/promises";
import { join } from "node:path";
import { type AgentNotePayload, type AgentNoteSuccess, isAgentSession, NOTE_MAX_BYTES, type Node, type Principal } from "@finisher/contracts";
import { createBeneath, mkdirBeneath } from "@finisher/fin-node";
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../control/db.ts";
import { attempt, finError } from "../errors.ts";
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

/** How many numbers past the next one a note tries before its folder counts as crowded. */
export const NOTE_NAME_TRIES = 64;

/**
 * The note's file: `<rel>/NNNN.md` in `dir`, the first free number from `from`, created beneath
 * `base` (see the header). A link swapped in on the way is `PATH_NOT_ALLOWED`.
 */
async function writeFile(base: string, dir: string, rel: string, from: number, text: string): Promise<string> {
  const bytes = Buffer.from(text, "utf8");
  for (let seq = from; seq < from + NOTE_NAME_TRIES; seq++) {
    const name = `${String(seq).padStart(4, "0")}.md`;
    try {
      await createBeneath(base, join(dir, name), bytes);
      return `${rel}/${name}`;
    } catch (e) {
      if (code(e) === "PATH_NOT_ALLOWED") throw outside(rel);
      if (code(e) !== "ALREADY_EXISTS") throw e;
    }
  }
  throw finError("PATH_NOT_ALLOWED", "the session's notes folder has no free name", { path: rel, reason: "noFreeName", tried: NOTE_NAME_TRIES }, "remove the files the session planted in workspace/<session>/notes and run fin note again");
}

/** `agent.note` for `p`. */
export function agentNote(deps: NoteDeps, p: Principal, req: AgentNotePayload) {
  return attempt(async (): Promise<AgentNoteSuccess> => {
    const s = isAgentSession(p) ? deps.store.get(p.id) : undefined;
    if (s === undefined) throw noSession();
    if (s.projectId !== req.projectId) throw finError("PROJECT_NOT_FOUND", "no such project", { projectId: req.projectId }, "note in your own project: run fin note without --project");
    const bytes = Buffer.byteLength(req.text, "utf8");
    if (bytes === 0) throw empty();
    if (bytes > NOTE_MAX_BYTES) throw tooLong(bytes);
    const root = deps.dirOf(s.projectId);
    if (root === undefined) throw finError("PROJECT_NOT_FOUND", "the session's project is not open on this server", { projectId: s.projectId });
    const runId = deps.store.activeRun(s.id) ?? deps.store.runs(s.id).at(-1)?.id;
    if (runId === undefined) throw finError("INVALID_REQUEST", "the session has no run yet: a note is a node of a run", { field: "session", reason: "noRun" }, "write the note once the session has started a run");
    const rel = `workspace/${s.id}/notes`;
    const project = await realpath(root);
    try {
      await mkdirBeneath(project, join(project, rel));
    } catch (e) {
      throw code(e) === "PATH_NOT_ALLOWED" ? outside(rel) : e;
    }
    // The base `createBeneath` decides beneath: the project folder's real path, or on Windows the
    // session's workspace, as `localFrameReader` reads.
    const base = process.platform === "win32" ? join(project, "workspace", s.id) : project;
    const file = await writeFile(base, join(project, rel), rel, deps.store.notes.count(s.id) + 1, req.text);
    const { node } = await deps.append({ sessionId: s.id, runId, kind: "note", payload: { text: req.text } });
    return { node: node.id, file };
  });
}
