// `workspace.list|gc` on a server (plan 7G Task 11, Decision 13): an agent's gc asks a person
// through the built-in managed `builtin.workspace-gc` ask (#731; no bundled role carries a gc rule
// any more) with the list on the card, and an approval deletes exactly that list; a session-less
// agent credential's deletion is `APPROVAL_REQUIRED`; `agent.session.delete {gcWorkspace}` (a
// person's) collects the deleted session's folder in the same call; a `plan` session's gc is `MODE_FORBIDS`; a deletion is audited
// without paths; a file any commit named (an undo restores it) is never listed; the console's
// `finisherd workspace gc` needs a terminal and a y.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CredentialFile, WorkspaceGcSuccess } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { commit, confirmed, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { person } from "./support/person.ts";

let tmp: string;
let server: AgentServer;
let local: NdjsonClient;
let projectId: string;
let dir: string;

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-workspace-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
  await server.start();
  local = await server.local();
  dir = join(tmp, "P");
  projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "Film", rate: "30" })).projectId;
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

const write = (rel: string, bytes = rel) => {
  const p = join(dir, rel);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, bytes);
};
const details = (e: Exit) => (e.ok ? undefined : (e.error.details as Record<string, unknown>));

/** An ended session with drafts, and a running session's client (a bundled role: no gc rule of its own). */
async function sessions(mode: "draft" | "plan" = "draft") {
  const ended = (await open(server.core, local, projectId)).session;
  ok(await local.call("agent.session.end", { sessionId: ended.id }));
  write(`workspace/${ended.id}/a.png`, "a");
  write(`workspace/${ended.id}/b.png`, "b");
  const opened = await open(server.core, local, projectId, { mode });
  server.core.store.startRun(opened.session.id, { trigger: "prompt" });
  const a = await server.agent(opened.credentialPath);
  return { ended, live: opened.session, a };
}

describe("workspace gc from an agent", () => {
  test("gc_asks_then_deletes_exact_list: the card shows the list; the approval deletes it and nothing else", async () => {
    const { ended, live, a } = await sessions();
    const owner = await server.console();
    // The dry run lists and opens no card.
    const listed = ok<WorkspaceGcSuccess>(await a.call("workspace.gc", { projectId, dryRun: true }));
    expect(listed.deletedFiles).toEqual([`workspace/${ended.id}/a.png`, `workspace/${ended.id}/b.png`]);
    expect(server.core.store.approvals(live.id)).toEqual([]);
    // The deletion asks: the card's arguments are the list.
    const asked = await a.call("workspace.gc", { projectId, list: listed.list });
    expect(code(asked)).toBe("APPROVAL_PENDING");
    const card = server.core.store.approval(String(details(asked)!.approval))!;
    expect(card.subject).toMatchObject({ command: "workspace.gc", rule: "builtin.workspace-gc", layer: "managed", args: { projectId, list: listed.list } });
    // Meanwhile a file is added and a listed one changes.
    write(`workspace/${ended.id}/new.png`, "new");
    write(`workspace/${ended.id}/b.png`, "b changed");
    ok(await confirmed(owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    const done = ok<WorkspaceGcSuccess>(await a.call("workspace.gc", { projectId, list: listed.list }));
    expect(done).toMatchObject({ deletedFiles: [`workspace/${ended.id}/a.png`], skipped: [{ path: `workspace/${ended.id}/b.png`, reason: "changed" }], bytes: 1 });
    expect(existsSync(join(dir, `workspace/${ended.id}/new.png`))).toBe(true);
    expect(readFileSync(join(dir, `workspace/${ended.id}/b.png`), "utf8")).toBe("b changed");
    // The grant was used once: another list asks again.
    const again = ok<WorkspaceGcSuccess>(await a.call("workspace.gc", { projectId, dryRun: true }));
    expect(code(await a.call("workspace.gc", { projectId, list: again.list }))).toBe("APPROVAL_PENDING");
    // gc_audited: one row of counts for the deletion, no path.
    const audit = ok<{ entries: Array<{ details: Record<string, unknown>; outcome: string; principalKind: string }> }>(await owner.call("auth.audit.list", { kind: "workspace.gc" }));
    expect(audit.entries).toHaveLength(1);
    expect(audit.entries[0]).toMatchObject({ outcome: "ok", principalKind: "agent", details: { projectId, count: 1, bytes: 1, skipped: 1, folders: 0 } });
    expect(JSON.stringify(audit.entries)).not.toContain("workspace/");
  });

  test("a_card_only_shows_a_server_made_list (review 7): a forged, unknown or missing list is refused before any card", async () => {
    const { live, a } = await sessions();
    const listed = ok<WorkspaceGcSuccess>(await a.call("workspace.gc", { projectId, dryRun: true }));
    const forged = { ...listed.list, count: 1, paths: listed.list.paths!.slice(0, 1) };
    for (const [list, reason] of [[forged, "listMismatch"], [{ ...listed.list, hash: "sha256:00" }, "listExpired"], [undefined, "listRequired"]] as const) {
      const e = await a.call("workspace.gc", { projectId, ...(list === undefined ? {} : { list }) });
      expect([code(e), details(e)?.reason], reason).toEqual(["INVALID_REQUEST", reason]);
    }
    expect(server.core.store.approvals(live.id)).toEqual([]);
    // The list's shape is bounded: at most 50 paths.
    const long = await a.call("workspace.gc", { projectId, list: { ...listed.list, paths: Array.from({ length: 51 }, (_, i) => `p${i}`) } });
    expect(code(long)).toBe("INVALID_REQUEST");
    expect(server.core.store.approvals(live.id)).toEqual([]);
    expect(listed.deletedFiles.every((p) => existsSync(join(dir, p)))).toBe(true);
  });

  test("a session-less agent credential's deletion is APPROVAL_REQUIRED (#731): no card, nothing deleted; its dry run lists", async () => {
    const { ended } = await sessions();
    const owner = await server.console();
    const minted = ok<{ file: CredentialFile }>(await confirmed(owner, "auth.credential.mint", { kind: "agent", label: "gc", scopes: ["project.read", "project.write"], projects: [projectId] }));
    const { client: bare } = await server.proveAs(minted.file);
    const listed = ok<WorkspaceGcSuccess>(await bare.call("workspace.gc", { projectId, dryRun: true }));
    expect(listed.deletedFiles).toEqual([`workspace/${ended.id}/a.png`, `workspace/${ended.id}/b.png`]);
    const asked = await bare.call("workspace.gc", { projectId, list: listed.list });
    expect(code(asked)).toBe("APPROVAL_REQUIRED");
    expect(existsSync(join(dir, `workspace/${ended.id}/a.png`))).toBe(true);
    // A person's deletion of the same list goes ahead.
    expect(ok<WorkspaceGcSuccess>(await local.call("workspace.gc", { projectId, list: listed.list })).deletedFiles).toHaveLength(2);
  });

  test("a reader is SCOPE_DENIED before its list is checked, and cannot refresh a kept list (re-review 5)", async () => {
    await sessions();
    const owner = await server.console();
    const minted = ok<{ file: CredentialFile }>(await confirmed(owner, "auth.credential.mint", { kind: "agent", label: "reader", scopes: ["project.read"], projects: [projectId] }));
    const { client: reader } = await server.proveAs(minted.file);
    const listed = ok<WorkspaceGcSuccess>(await local.call("workspace.gc", { projectId, dryRun: true }));
    for (const payload of [{ projectId, list: listed.list }, { projectId, list: { hash: "sha256:00" } }, { projectId }]) {
      expect(code(await reader.call("workspace.gc", payload))).toBe("SCOPE_DENIED");
    }
  });

  test("gc_from_plan_mode_refused: MODE_FORBIDS, dry run or not; ls is allowed", async () => {
    const { a } = await sessions("plan");
    for (const payload of [{ projectId, dryRun: true }, { projectId, list: { hash: "sha256:00" } }]) {
      const e = await a.call("workspace.gc", payload);
      expect([code(e), details(e)?.mode, details(e)?.command]).toEqual(["MODE_FORBIDS", "plan", "workspace.gc"]);
    }
    ok(await a.call("workspace.list", { projectId }));
  });
});

describe("agent.session.delete {gcWorkspace} (#731)", () => {
  test("a person's delete collects the session's unregistered files and its folder in the same call, audited as a gc", async () => {
    const { ended } = await sessions();
    const owner = await server.console();
    const done = ok<{ deleted: true; gc?: WorkspaceGcSuccess }>(await confirmed(owner, "agent.session.delete", { sessionId: ended.id, gcWorkspace: true }));
    expect(done.gc).toMatchObject({ deletedFiles: [`workspace/${ended.id}/a.png`, `workspace/${ended.id}/b.png`], bytes: 2, foldersTotal: 1 });
    expect(existsSync(join(dir, "workspace", ended.id))).toBe(false);
    const audit = ok<{ entries: Array<{ details: Record<string, unknown>; principalKind: string }> }>(await owner.call("auth.audit.list", { kind: "workspace.gc" }));
    expect(audit.entries).toHaveLength(1);
    expect(audit.entries[0]).toMatchObject({ principalKind: "console", details: { projectId, count: 2, folders: 1 } });
  });

  test("without the flag the folder stays, tombstoned: a later gc collects it, root and all", async () => {
    const { ended } = await sessions();
    const done = ok<{ deleted: true; gc?: unknown }>(await confirmed(await server.console(), "agent.session.delete", { sessionId: ended.id }));
    expect(done).toEqual({ deleted: true });
    expect(existsSync(join(dir, `workspace/${ended.id}/a.png`))).toBe(true);
    const listed = ok<WorkspaceGcSuccess>(await local.call("workspace.gc", { projectId, dryRun: true }));
    expect(listed.deletedFiles).toEqual([`workspace/${ended.id}/a.png`, `workspace/${ended.id}/b.png`]);
    expect(ok<WorkspaceGcSuccess>(await local.call("workspace.gc", { projectId, list: listed.list })).foldersTotal).toBe(1);
    expect(existsSync(join(dir, "workspace", ended.id))).toBe(false);
  });

  test("an agent cannot reach it: agent.session.delete is a session driver's (a person's), flag or not", async () => {
    const { ended, a } = await sessions();
    const e = await a.call("agent.session.delete", { sessionId: ended.id, gcWorkspace: true, challenge: "x" });
    expect(code(e)).toBe("SCOPE_DENIED");
    expect(existsSync(join(dir, `workspace/${ended.id}/a.png`))).toBe(true);
    expect(server.core.store.get(ended.id)).toBeDefined();
  });
});

describe("history", () => {
  const image = (id: string, path: string, op = "asset.add") => ({ op, id, kind: "image", location: { root: { kind: "project" }, path }, fingerprint: `fp2:${blake3Hex(Buffer.from(path))}`, image: { width: 2, height: 2 } });

  test("gc_keeps_history_files: an asset updated, then removed: undo restores its old placement, which gc never lists", async () => {
    const v1 = "assets/logo-1111111111111111.png";
    const v2 = "assets/logo-2222222222222222.png";
    write(v1, "one");
    write(v2, "two");
    const added = ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx("01GCH00000000000000000000A", 0, [image("$a", v1)])));
    const asset = added.bindings.$a!;
    ok(await commit(local, projectId, tx("01GCH00000000000000000000B", 1, [image(asset, v2, "asset.update")])));
    ok(await commit(local, projectId, tx("01GCH00000000000000000000C", 2, [{ op: "asset.remove", id: asset }])));
    // Placed long ago, and (a crash between commit and mark, #502) never marked committed.
    for (const [path, bytes] of [[v1, "one"], [v2, "two"]] as const) server.core.store.placements.record({ projectId, path, blake3: blake3Hex(Buffer.from(bytes)), at: 0 });
    expect(server.core.store.placements.list(projectId).every((p) => p.committedAt === undefined)).toBe(true);
    // Neither is used by the head, and neither is a candidate.
    const listed = ok<WorkspaceGcSuccess>(await local.call("workspace.gc", { projectId, dryRun: true, olderMs: 1 }));
    expect(listed.deletedFiles).toEqual([]);
    // Undo both: the asset points at the first copy again, which is still there.
    ok(await local.call("history.undo", { projectId, branch: "main", txId: "01GCH00000000000000000000D", author: "test" }));
    ok(await local.call("history.undo", { projectId, branch: "main", txId: "01GCH00000000000000000000E", author: "test" }));
    const snap = ok<{ project: { assets: Record<string, { location: { path: string } }> } }>(await local.call("snapshot.get", { projectId, branch: "main" }));
    expect(snap.project.assets[asset]?.location.path).toBe(v1);
    expect(readFileSync(join(dir, v1), "utf8")).toBe("one");
  });
});

describe("finisherd workspace gc", () => {
  const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };
  async function run(argv: string[], prompt: Prompt = NOT_A_TERMINAL) {
    let out = "";
    let err = "";
    const exit = await runConsole([...argv, "--server-data", server.serverData], { prompt, output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) } });
    return { exit, out, err };
  }

  test("console_gc_confirms: a terminal, the count and a y; non-TTY refused before anything", async () => {
    const { ended } = await sessions();
    const args = ["workspace", "gc", "--project", projectId];
    const refused = await run(args);
    expect(refused.exit).toBe(7);
    expect(refused.err).toContain("CONSOLE_NEEDS_TTY");
    const no = person("n");
    expect((await run(args, no)).err).toContain("CONFIRMATION_REQUIRED");
    expect(no.shown[0]).toContain("This deletes 2 files");
    expect(no.shown[0]).toContain(`workspace/${ended.id}/a.png`);
    expect(no.asked).toEqual(["Proceed? [y/N] "]);
    expect(existsSync(join(dir, `workspace/${ended.id}/a.png`))).toBe(true);
    const yes = person();
    const done = await run([...args, "--json"], yes);
    expect(done.exit, done.err).toBe(0);
    expect(JSON.parse(done.out)).toMatchObject({ deletedFiles: [`workspace/${ended.id}/a.png`, `workspace/${ended.id}/b.png`], bytes: 2 });
    expect(existsSync(join(dir, `workspace/${ended.id}/a.png`))).toBe(false);
    // Nothing left: nothing is asked.
    const quiet = person();
    expect((await run(args, quiet)).out).toContain("Nothing to delete.");
    expect(quiet.asked).toEqual([]);
    // `--older` takes the fin grammar, `<n>d|h|m` (review 11); a bare number is refused.
    const bare = await run([...args, "--older", "7"], person());
    expect([bare.exit, bare.err.includes("--older takes a duration")]).toEqual([2, true]);
    const aged = await run([...args, "--older", "36h"], person());
    expect(aged.out, aged.err).toContain("Nothing to delete.");
  });

  test("an emptied tombstoned folder is offered and removed though no file is listed (#731 review)", async () => {
    const { ended } = await sessions();
    for (const f of ["a.png", "b.png"]) rmSync(join(dir, "workspace", ended.id, f));
    mkdirSync(join(dir, "workspace", ended.id, "sub"));
    ok(await confirmed(await server.console(), "agent.session.delete", { sessionId: ended.id }));
    const yes = person();
    const done = await run(["workspace", "gc", "--project", projectId, "--json"], yes);
    expect(done.exit, done.err).toBe(0);
    expect(yes.shown[0]).toContain("1 emptied session folder");
    expect(JSON.parse(done.out)).toMatchObject({ deletedFiles: [], foldersTotal: 2 });
    expect(existsSync(join(dir, "workspace", ended.id))).toBe(false);
  });
});
