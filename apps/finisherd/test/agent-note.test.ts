// `agent.note` and the `note` node (plan 7G Task 7, Decision 17): a session principal's note is
// a node of its current run (the latest run when it is idle) and a file `workspace/<s>/notes/
// <seq>.md` the server writes (so a `plan` session can note); the answer is `{node, file}`. A
// person is `SCOPE_DENIED {reason: noSession}`; over 16 KiB is `INVALID_REQUEST {field: text}`.
// Notes show in `agent.context` (the newest 5, 200 characters each) and in `agent.watch`.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type AgentContextSuccess, NOTE_MAX_BYTES, type Node, type Session, type WatchItem } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import { NOTE_NAME_TRIES } from "../src/agent/notes.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { DIR_LINK, symlinkOrSkip } from "./support/link-or-skip.ts";

let tmp: string;
let server: AgentServer;
let local: NdjsonClient;
let projectId: string;
let projectDir: string;

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "fin-note-"));
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  writeFileSync(join(serverData, "settings.json"), "{}");
  server = new AgentServer(serverData);
  await server.start();
  local = await server.local();
  projectDir = join(tmp, "P");
  projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "Film", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01NOTE00000000000000000000", 0, [addAsset()])));
});
afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

const store = () => server.core.store;
const clientOf = (s: Session) => server.agent(credentialPath(store().root, s.id));
const notesDir = (s: Session) => join(projectDir, "workspace", s.id, "notes");
const note = (c: NdjsonClient, text: string, project = projectId) => c.call("agent.note", { projectId: project, text });
type Noted = { node: string; path: string };

/** A session with its run going (`running`) or, `idle: true`, with its run ended. */
async function session(o: { mode?: "plan" | "draft"; idle?: boolean } = {}): Promise<Session> {
  const { session: s } = await open(server.core, local, projectId, { mode: o.mode ?? "draft" });
  const { run } = store().startRun(s.id, { trigger: "prompt" });
  if (o.idle === true) store().apply(s.id, { kind: "runEnded", runId: run.id, stop: "end_turn" });
  return s;
}

/** The first item of `agent.watch` from `fromSeq`. */
async function firstItem(sessionId: string, fromSeq: number): Promise<WatchItem> {
  const items: WatchItem[] = [];
  const s = local.stream("agent.watch", { sessionId, fromSeq }, (v) => {
    items.push(v as WatchItem);
    local.interrupt(s.id);
  });
  await s.done;
  return items[0]!;
}

describe("agent.note", () => {
  test("note_appends_node_and_file: a node of the active run, the text in workspace/<s>/notes/0001.md, seen by agent.watch", async () => {
    const s = await session();
    const answer = ok<Noted>(await note(await clientOf(s), "the intro is the weak spot\nfix it after the audio pass"));
    expect(answer.path).toBe(`workspace/${s.id}/notes/0001.md`);
    expect(readFileSync(join(notesDir(s), "0001.md"), "utf8")).toBe("the intro is the weak spot\nfix it after the audio pass");

    const nodes = store().nodes(s.id).filter((n) => n.kind === "note");
    expect(nodes).toHaveLength(1);
    expect(nodes[0]).toMatchObject({ id: answer.node, runId: store().activeRun(s.id), payload: { text: "the intro is the weak spot\nfix it after the audio pass" } });
    const seen = await firstItem(s.id, nodes[0]!.seq);
    expect(seen).toMatchObject({ type: "nodeAdded", nodeInfo: { id: answer.node, kind: "note" } });

    // The second note is the second file; the number is the note's, not the node's.
    const again = ok<Noted>(await note(await clientOf(s), "second"));
    expect(again.path).toBe(`workspace/${s.id}/notes/0002.md`);
    expect(readdirSync(notesDir(s)).sort()).toEqual(["0001.md", "0002.md"]);
  });

  test("note_when_idle: the session's latest run takes the node; a session that never ran is noRun", async () => {
    const s = await session({ idle: true });
    const { run: second } = store().startRun(s.id, { trigger: "prompt" });
    store().apply(s.id, { kind: "runEnded", runId: second.id, stop: "end_turn" });
    expect(store().activeRun(s.id)).toBeNull();
    expect(store().runs(s.id)).toHaveLength(2);
    const answer = ok<Noted>(await note(await clientOf(s), "between runs"));
    const n = store().nodes(s.id).find((x) => x.id === answer.node)!;
    expect(n).toMatchObject({ kind: "note", runId: second.id });
    expect(readFileSync(join(projectDir, answer.path), "utf8")).toBe("between runs");

    // Owner decision (2026-11-20): a session with no run at all is INVALID_REQUEST {reason: noRun}.
    const { session: fresh } = await open(server.core, local, projectId, { mode: "draft" });
    const refused = await note(await clientOf(fresh), "too early");
    expect(code(refused)).toBe("INVALID_REQUEST");
    expect((refused as { error: { details: { reason: string } } }).error.details.reason).toBe("noRun");
    expect(existsSync(notesDir(fresh))).toBe(false);
  });

  test("note_other_project_refused: a session naming another project is PROJECT_NOT_FOUND; no node, no file", async () => {
    const s = await session();
    const otherDir = join(tmp, "Q");
    const other = ok<{ projectId: string }>(await local.call("project.create", { dir: otherDir, name: "Other", rate: "30" })).projectId;
    const c = await clientOf(s);
    for (const project of [other, "01NOSUCHPROJECT00000000000"]) {
      const refused = await note(c, "not mine", project);
      expect(code(refused), project).toBe("PROJECT_NOT_FOUND");
    }
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(0);
    expect(existsSync(notesDir(s))).toBe(false);
    expect(existsSync(join(otherDir, "workspace"))).toBe(false);
  });

  test("note_size_limit: 16 KiB fits, 16 KiB + 1 byte is INVALID_REQUEST {field: text}, and an empty text too; nothing is written", async () => {
    const s = await session();
    const c = await clientOf(s);
    ok(await note(c, "a".repeat(NOTE_MAX_BYTES)));
    const over = await note(c, "a".repeat(NOTE_MAX_BYTES + 1));
    expect(code(over)).toBe("INVALID_REQUEST");
    expect((over as { error: { details: { field: string } } }).error.details.field).toBe("text");
    // Bytes, not characters: 8,193 two-byte characters are over the limit.
    expect(code(await note(c, "é".repeat(NOTE_MAX_BYTES / 2 + 1)))).toBe("INVALID_REQUEST");
    expect(code(await note(c, ""))).toBe("INVALID_REQUEST");
    expect(readdirSync(notesDir(s))).toEqual(["0001.md"]);
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(1);
  });

  test("note_from_person_refused: SCOPE_DENIED {reason: noSession}; nothing is written", async () => {
    const s = await session();
    const refused = await note(local, "I am not a session");
    expect(code(refused)).toBe("SCOPE_DENIED");
    expect((refused as { error: { details: { reason: string } } }).error.details.reason).toBe("noSession");
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(0);
    expect(existsSync(join(projectDir, "workspace", s.id, "notes"))).toBe(false);
  });

  test("note_in_plan_mode_allowed: a plan session notes (the server writes its workspace)", async () => {
    const s = await session({ mode: "plan" });
    const answer = ok<Noted>(await note(await clientOf(s), "plan: trim, then colour"));
    expect(readFileSync(join(projectDir, answer.path), "utf8")).toBe("plan: trim, then colour");
  });

  test("note_file_stays_in_the_workspace: a notes/ link out of it is refused, nothing is written outside", async () => {
    const s = await session();
    const outside = join(tmp, "outside");
    mkdirSync(outside);
    mkdirSync(join(projectDir, "workspace", s.id), { recursive: true });
    symlinkSync(outside, notesDir(s), DIR_LINK);
    const refused = await note(await clientOf(s), "escape");
    expect(code(refused)).toBe("PATH_NOT_ALLOWED");
    expect(readdirSync(outside)).toEqual([]);
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(0);
    // A file planted at the next number is stepped over, never overwritten.
    rmSync(notesDir(s));
    mkdirSync(notesDir(s));
    writeFileSync(join(notesDir(s), "0001.md"), "the agent's own file");
    const next = ok<Noted>(await note(await clientOf(s), "mine"));
    expect(next.path).toBe(`workspace/${s.id}/notes/0002.md`);
    expect(readFileSync(join(notesDir(s), "0001.md"), "utf8")).toBe("the agent's own file");
    // A link planted at the next number is an existing name: stepped over, never followed.
    symlinkOrSkip(join(outside, "planted.md"), join(notesDir(s), "0003.md"), false);
    const past = ok<Noted>(await note(await clientOf(s), "past the link"));
    expect(past.path).toBe(`workspace/${s.id}/notes/0004.md`);
    expect(readFileSync(join(notesDir(s), "0004.md"), "utf8")).toBe("past the link");
    expect(readdirSync(outside)).toEqual([]);
    // A crowd of planted names is a bounded search: refused, nothing written, no node.
    for (let i = 5; i < 5 + NOTE_NAME_TRIES; i++) writeFileSync(join(notesDir(s), `${String(i).padStart(4, "0")}.md`), "planted");
    const crowded = await note(await clientOf(s), "no room");
    expect(code(crowded)).toBe("PATH_NOT_ALLOWED");
    expect(crowded.ok ? undefined : crowded.error.details).toMatchObject({ reason: "noFreeName" });
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(2);
  });

  test("notes_in_context: the count, the newest 5 and 200 characters of each", async () => {
    const s = await session();
    const c = await clientOf(s);
    const ids: string[] = [];
    for (let i = 1; i <= 7; i++) ids.push(ok<Noted>(await note(c, i === 7 ? `${"x".repeat(250)}tail` : `note ${i}`)).node);
    const got = ok<AgentContextSuccess>(await c.call("agent.context", { projectId }));
    expect(got.notesTotal).toBe(7);
    expect(got.notes!.map((n) => n.node)).toEqual([ids[6], ids[5], ids[4], ids[3], ids[2]]);
    expect(got.notes![0]!.text).toBe("x".repeat(200));
    expect(got.notes![1]!.text).toBe("note 6");
    // A note over the node's inline size (4 KiB, a blob) reads the same.
    const big = ok<Noted>(await note(c, `${"é".repeat(3000)}end`)).node;
    const again = ok<AgentContextSuccess>(await c.call("agent.context", { projectId }));
    expect(again.notes![0]).toMatchObject({ node: big, text: "é".repeat(200) });
    // A session sees its own notes only; a person none.
    const other = await session();
    const theirs = ok<AgentContextSuccess>(await (await clientOf(other)).call("agent.context", { projectId }));
    expect(theirs.notes).toEqual([]);
    expect(theirs.notesTotal).toBe(0);
    expect(ok<AgentContextSuccess>(await local.call("agent.context", { projectId })).notes).toBeUndefined();
  });

  test("a note node has the kind and payload the contracts name", async () => {
    const s = await session();
    ok(await note(await clientOf(s), "shape"));
    const n = store().nodes(s.id).find((x) => x.kind === "note") as Node;
    expect(Object.keys(n.payload as object)).toEqual(["text"]);
  });

  // #396 (review B3): the project folder's real path is taken when the project is opened. A
  // project folder replaced since (by a link, or by another folder) gets no note: nothing is made
  // where the link leads or in the stand-in, and no node is appended.
  test("note_refused_when_the_project_folder_was_replaced", async () => {
    const s = await session();
    const c = await clientOf(s);
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(join(elsewhere, "workspace", s.id, "notes"), { recursive: true });
    renameSync(projectDir, `${projectDir}.moved`);
    symlinkSync(elsewhere, projectDir, DIR_LINK);
    const linked = await note(c, "through the link");
    expect(code(linked)).toBe("PATH_NOT_ALLOWED");
    expect(linked.ok ? undefined : linked.error.details).toMatchObject({ reason: "projectReplaced" });
    expect(JSON.stringify(linked)).not.toContain(elsewhere);
    expect(readdirSync(join(elsewhere, "workspace", s.id, "notes"))).toEqual([]);
    // A plain folder in its place (another inode) is refused too.
    rmSync(projectDir);
    mkdirSync(projectDir);
    expect(code(await note(c, "stand-in"))).toBe("PATH_NOT_ALLOWED");
    expect(readdirSync(projectDir)).toEqual([]);
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(0);
    // Back in place, the note is written.
    rmSync(projectDir, { recursive: true });
    renameSync(`${projectDir}.moved`, projectDir);
    expect(ok<Noted>(await note(c, "home again")).path).toBe(`workspace/${s.id}/notes/0001.md`);
  });

  // #620: a project closed by the person (or idle) is not reopened for a note: the root
  // recorded when it opened takes it. A project this server process never opened is opened, and
  // a failed open is that open's error, not "not open on this server".
  test("note_root_without_reopening_and_open_errors_as_they_are", async () => {
    const s = await session();
    const open = async () => ok<{ projects: Array<{ projectId: string; open: boolean }> }>(await local.call("project.list", {})).projects.find((p) => p.projectId === projectId)?.open;
    ok(await local.call("project.close", { projectId }));
    expect(await open()).toBe(false);
    expect(ok<Noted>(await note(await clientOf(s), "closed")).path).toBe(`workspace/${s.id}/notes/0001.md`);
    expect(await open(), "not reopened").toBe(false);
    // A restarted server, the project's database a folder: the open's error passes through.
    await server.stop();
    const db = join(server.serverData, "projects", projectId, "project.fdb");
    rmSync(db);
    mkdirSync(db);
    await server.start();
    local = await server.local();
    const failed = await note(await clientOf(s), "after the restart");
    expect(code(failed)).toBe("IO_ERROR");
    expect(store().nodes(s.id).filter((n) => n.kind === "note")).toHaveLength(1);
  });
});
