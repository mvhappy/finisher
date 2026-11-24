// The sessions of a key's project as the run's server lists them (#587): `agent.session.list`
// answers a page (50 by default, at most 200) and a `next` cursor while more remain, so the
// driver's lookups (the resume's started session, Decision 17's child sessions) page through.
import { consoleCall, type EvalServer } from "./server.ts";

/** A listed session: its id, and its parent when it is a child. */
export interface ListedSession {
  id: string;
  parent?: string;
}

/** Every session of the project, newest first. */
export async function listSessions(server: EvalServer, projectId: string): Promise<ListedSession[]> {
  const all: ListedSession[] = [];
  let cursor: string | undefined;
  const seen = new Set<string>();
  do {
    const page: { sessions: ListedSession[]; next?: string } = await consoleCall(server, "agent.session.list", { projectId, limit: 200, ...(cursor === undefined ? {} : { cursor }) }, false);
    all.push(...page.sessions);
    cursor = page.next;
    // A server that repeats a cursor would page forever: stop at the first repeat.
    if (cursor !== undefined && seen.has(cursor)) break;
    if (cursor !== undefined) seen.add(cursor);
  } while (cursor !== undefined);
  return all;
}
