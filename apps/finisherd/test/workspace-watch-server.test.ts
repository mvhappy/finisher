// `workspace.watch` on a server (plan 7G Task 12, Decision 14): a person's stream, an agent
// principal refused, a real commit registering a draft, and the stream ending with the project.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { WorkspaceWatchEvent } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;
let local: NdjsonClient;
let projectId: string;
let dir: string;

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-wswatch-"));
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

const write = (rel: string, bytes: string) => {
  const p = join(dir, rel);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, bytes);
};
const waitFor = async (f: () => boolean, ms = 8000) => {
  const until = Date.now() + ms;
  while (!f()) {
    if (Date.now() > until) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 10));
  }
};
const image = (id: string, path: string) => ({ op: "asset.add", id, kind: "image", location: { root: { kind: "project" }, path }, fingerprint: `fp2:${blake3Hex(Buffer.from(path))}`, image: { width: 2, height: 2 } });

describe("workspace.watch on a server", () => {
  test("snapshot_then_events: a placement committed on main registers the draft", async () => {
    write("workspace/S1/draft.png", "draft");
    write("workspace/S1/logo.png", "LOGO");
    const seen: WorkspaceWatchEvent[] = [];
    const watch = local.stream("workspace.watch", { projectId }, (v) => seen.push(v as WorkspaceWatchEvent));
    await waitFor(() => seen.length === 1);
    expect(seen[0]).toMatchObject({ type: "snapshot", truncated: false });
    expect((seen[0] as unknown as { files: Array<{ path: string }> }).files.map((f) => f.path)).toEqual(["workspace/S1/draft.png", "workspace/S1/logo.png"]);
    // `fin asset add` places `logo.png` into assets/ and commits it.
    const placed = "assets/logo-0123456789abcdef.png";
    write(placed, "LOGO");
    server.core.store.placements.record({ projectId, path: placed, blake3: blake3Hex(Buffer.from("LOGO")), at: Date.now() });
    ok(await commit(local, projectId, tx("01WWATCH0000000000000000A1", 0, [image("$a", placed)])));
    await waitFor(() => seen.some((e) => e.type === "registered"));
    expect(seen.at(-1)).toMatchObject({ type: "registered", file: { path: "workspace/S1/logo.png", registered: true } });
    local.interrupt(watch.id);
  });

  test("agent_principal_refused: the stream is for the UI", async () => {
    const opened = await open(server.core, local, projectId);
    server.core.store.startRun(opened.session.id, { trigger: "prompt" });
    const a = await server.agent(opened.credentialPath);
    const watch = a.stream("workspace.watch", { projectId }, () => undefined);
    expect(code(await watch.done)).toBe("SCOPE_DENIED");
    // `workspace.list` is the agent's way to see its drafts.
    ok(await a.call("workspace.list", { projectId }));
  });

  test("watch_ends_on_project_close", async () => {
    const seen: WorkspaceWatchEvent[] = [];
    const watch = local.stream("workspace.watch", { projectId }, (v) => seen.push(v as WorkspaceWatchEvent));
    await waitFor(() => seen.length === 1);
    ok(await local.call("project.close", { projectId }));
    expect(code(await watch.done)).toBe("ENGINE_CLOSED");
  });
});
