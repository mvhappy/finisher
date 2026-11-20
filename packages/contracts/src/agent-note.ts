// `agent.note` (plan 7G Task 7, Decision 17; spec 7 §11.2): a session's own note. The server
// appends a `note` node (payload `{text}`) to the session's current run (its latest run when it
// is idle) and writes `workspace/<session>/notes/<seq>.md`, so a `plan` session can note too (the
// write is the server's, not the agent's). A session principal only; a person is
// `SCOPE_DENIED {reason: noSession}`, a session naming another project `PROJECT_NOT_FOUND`.
import { Schema } from "effect";

/** The longest note, in bytes of UTF-8: over it is `INVALID_REQUEST {field: text}`. */
export const NOTE_MAX_BYTES = 16 * 1024;

/** `projectId`: the session's own project (`fin note` sends it as `fin context` does). */
export const AgentNotePayload = Schema.Struct({ projectId: Schema.String, text: Schema.String });
export type AgentNotePayload = typeof AgentNotePayload.Type;

/** `node`: the note node's id; `file`: its text's path, relative to the project folder. */
export const AgentNoteSuccess = Schema.Struct({ node: Schema.String, file: Schema.String });
export type AgentNoteSuccess = typeof AgentNoteSuccess.Type;
