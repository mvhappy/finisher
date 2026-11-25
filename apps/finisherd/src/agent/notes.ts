// `agent.note` (plan 7G Task 7, Decision 17; spec 7 §11.2): a session's own note. The server
// writes `workspace/<session>/notes/<seq>.md` itself (so a `plan` session, which cannot write,
// can note) and appends a `note` node (payload `{text}`) to the session's active run, or to its
// latest run when it is idle (a node belongs to a run: `nodes.runId` is not null, and Decision 20
// leaves the one agent migration to the placements). The answer is `{node, path}`; `path` is
// relative to the project folder.
//
// - **Session principals only:** a person (or any credential that is no session's) is
//   `SCOPE_DENIED {reason: noSession}` (the scope rule has no `kinds`: that refusal would be
//   `principalKind`); a session naming another project than its own is `PROJECT_NOT_FOUND`, as
//   `agent.context` answers. A session that never had a run is `INVALID_REQUEST {reason: noRun}`.
// - **The file stays in the workspace:** both writes start at the project folder as the registry
//   opened it (`rootOf`: its real path and identity then, #396 review B3). Each native call
//   compares that identity with the root handle it opened and writes through (#620), so a
//   folder replaced since (a link, another folder, nothing), even between the two calls, is
//   `PATH_NOT_ALLOWED {reason: projectReplaced}` naming the project folder, never followed (an
//   `lstat` check before the calls would only repeat it, a race apart). The
//   notes folder is made through fin-node's `mkdirBeneath`: one name at a time from the project
//   folder's handle, each made relative to its parent's open handle and opened without following
//   a link (a link or file the agent planted at a segment is `PATH_NOT_ALLOWED`; a folder it
//   swaps for a link meanwhile gets no empty folder where the link leads). The file is then
//   created through fin-node's `createBeneath` (the write twin of `readBeneath`, arch D52),
//   rooted at the project folder on every platform: its folder is reached again from the
//   project folder's handle one folder handle at a time (review B2: never by path, so a junction
//   at `workspace` swapped in between the two calls is refused, not entered) and the name is
//   created relative to that handle, so a sandboxed session that swaps a folder for a link gets
//   `PATH_NOT_ALLOWED`, never a file where the link leads; the name is created exclusively, so a
//   file or link already there is stepped over by the next number, never followed or
//   overwritten. A failed append leaves the file (a stray note in the session's own workspace
//   is harmless; an unlink by path could follow a swapped link).
// - **Not keyed:** a note is no project write; `--idem-key` is the flag guard's `USAGE`.
// - `SessionNotes` reads the notes of a session for `agent.context` (the count and the newest).
import { join } from "node:path";
import { type AgentNotePayload, type AgentNoteSuccess, isAgentSession, NOTE_MAX_BYTES, type Node, type Principal } from "@finisher/contracts";
import { createBeneath, mkdirBeneath } from "@finisher/fin-node";
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../control/db.ts";
import { attempt, finError } from "../errors.ts";
import type { TrustedRoot } from "../project-root.ts";
import { type NodeRow, toNode } from "./store-rows.ts";
import type { Appended, AgentStore, NewNode } from "./store.ts";

export interface NoteDeps {
  readonly store: AgentStore;
  /** The project's folder as the registry opened it (opened on demand), `undefined` when it cannot be. */
  readonly rootOf: (projectId: string) => Promise<TrustedRoot | undefined>;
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

/** The project folder (as the server opened it: never where a link in its place leads) was replaced. */
const replaced = (root: TrustedRoot) =>
  finError("PATH_NOT_ALLOWED", "the project folder is no longer the folder the server opened", { path: root.real, reason: "projectReplaced" }, "put the project folder back, or open it again where it is now, and run fin note again");

/** A native refusal as the note's: the root's identity is `projectReplaced`, any other link or file on the way `workspaceLink`. */
const refusedAs = (e: unknown, root: TrustedRoot, rel: string): unknown => {
  if (code(e) !== "PATH_NOT_ALLOWED") return e;
  return (e as { details?: { reason?: unknown } }).details?.reason === "projectReplaced" ? replaced(root) : outside(rel);
};

const outside = (path: string) => finError("PATH_NOT_ALLOWED", "the session's notes folder is not a plain folder of its workspace", { path, reason: "workspaceLink" }, "remove the link or file the session planted at workspace/<session>/notes and run fin note again");

/** How many numbers past the next one a note tries before its folder counts as crowded. */
export const NOTE_NAME_TRIES = 64;

/**
 * The note's file: `<rel>/NNNN.md` in `dir`, the first free number from `from`, created beneath
 * `root` (see the header). A link swapped in on the way is `PATH_NOT_ALLOWED`.
 */
async function writeFile(root: TrustedRoot, dir: string, rel: string, from: number, text: string): Promise<string> {
  const bytes = Buffer.from(text, "utf8");
  for (let seq = from; seq < from + NOTE_NAME_TRIES; seq++) {
    const name = `${String(seq).padStart(4, "0")}.md`;
    try {
      await createBeneath(root.real, join(dir, name), bytes, { dev: root.dev, ino: root.ino });
      return `${rel}/${name}`;
    } catch (e) {
      if (code(e) !== "ALREADY_EXISTS") throw refusedAs(e, root, rel);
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
    const root = await deps.rootOf(s.projectId);
    if (root === undefined) throw finError("PROJECT_NOT_FOUND", "the session's project is not open on this server", { projectId: s.projectId });
    const runId = deps.store.activeRun(s.id) ?? deps.store.runs(s.id).at(-1)?.id;
    if (runId === undefined) throw finError("INVALID_REQUEST", "the session has no run yet: a note is a node of a run", { field: "session", reason: "noRun" }, "write the note once the session has started a run");
    const rel = `workspace/${s.id}/notes`;
    const project = root.real;
    try {
      await mkdirBeneath(project, join(project, rel), { dev: root.dev, ino: root.ino });
    } catch (e) {
      throw refusedAs(e, root, rel);
    }
    const file = await writeFile(root, join(project, rel), rel, deps.store.notes.count(s.id) + 1, req.text);
    const { node } = await deps.append({ sessionId: s.id, runId, kind: "note", payload: { text: req.text } });
    return { node: node.id, path: file };
  });
}
