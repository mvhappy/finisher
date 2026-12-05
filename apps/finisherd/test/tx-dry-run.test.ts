// `tx.commit {dryRun: true}` (spec 4 §4.9.7 question 10, owner decision 2026-11-21): the server
// answers the planned `CommittedTx` (its bindings under the project's tag) to a principal holding
// only `project.read`, keeps and publishes nothing, and the real commit that follows mints the
// same bindings; `server.hello` announces `tx.commit.dryRun`. A server in this process, a
// console minting an agent credential, the agent proving it over the socket.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type CredentialFile, TX_COMMIT_DEDUPED_CAPABILITY, TX_COMMIT_DRY_RUN_CAPABILITY } from "@finisher/contracts";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, expect, test } from "vitest";
import { b64u, canonicalEndpoint, proveMac } from "../src/auth/crypto.ts";
import { CAPABILITIES, RPC_TAGS } from "../src/handlers.ts";
import { serve, StderrLogger } from "../src/server.ts";
import { addAsset, confirmed, connectProved, type Exit, generationOf, hello, NdjsonClient, ok, type ServerInfo, tx } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let running: { fiber: Fiber.Fiber<unknown, unknown>; info: ServerInfo } | undefined;
const clients: NdjsonClient[] = [];

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-tx-dry-run-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  let ready!: (i: ServerInfo) => void;
  const info = new Promise<ServerInfo>((r) => (ready = r));
  const fiber = Effect.runFork(serve({ serverData, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)));
  running = { fiber, info: await info };
});

afterEach(async () => {
  for (const c of clients.splice(0)) await c.close();
  if (running !== undefined) await Effect.runPromise(Fiber.interrupt(running.fiber));
  running = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const code = (e: Exit) => (e.ok ? undefined : e.error.code);

async function connect(name: "local" | "console"): Promise<NdjsonClient> {
  const c = await connectProved({ info: running!.info, serverData }, name);
  clients.push(c);
  return c;
}

/** An agent credential with `scopes` for `projectId`, proved on a new connection. */
async function agentWith(scopes: string[], projectId: string): Promise<NdjsonClient> {
  const { file } = ok<{ file: CredentialFile }>(await confirmed(await connect("console"), "auth.credential.mint", { kind: "agent", label: "dry", scopes, projects: [projectId] }));
  const info = running!.info;
  const client = await NdjsonClient.connect(info.socket);
  clients.push(client);
  const { clientNonce, exit } = await hello(client, { env: file.env, endpoint: canonicalEndpoint(info.socket), credential: { kind: file.kind, id: file.id } });
  const answer = ok<{ envId: string; endpoint: string; serverNonce: string }>(exit);
  const mac = proveMac(b64u.decode(file.key)!, answer.envId, answer.endpoint, b64u.decode(answer.serverNonce)!, clientNonce);
  ok(await client.call("auth.prove", { mac: b64u.encode(mac) }));
  return client;
}

test("server_hello_announces_tx_commit_dry_run", async () => {
  expect(CAPABILITIES).toContain(TX_COMMIT_DRY_RUN_CAPABILITY);
  expect(RPC_TAGS).not.toContain(TX_COMMIT_DRY_RUN_CAPABILITY);
  // #617: its answers mark a committed txId's (`deduped: true`).
  expect(CAPABILITIES).toContain(TX_COMMIT_DEDUPED_CAPABILITY);
  expect([...CAPABILITIES]).toEqual([...CAPABILITIES].sort());
  const c = await NdjsonClient.connect(running!.info.socket);
  clients.push(c);
  const { exit } = await hello(c);
  expect(ok<{ capabilities: string[] }>(exit).capabilities).toContain("tx.commit.dryRun");
  expect(ok<{ capabilities: string[] }>(exit).capabilities).toContain("tx.commit.dryRun.deduped");
});

test("a_reader_plans_a_commit: tagged bindings, nothing kept or published, the real commit mints the same", async () => {
  const local = await connect("local");
  const dir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  // An agent adds only inside its project's folder (CTRL-9).
  const media = join(dir, "a.mov");
  writeFileSync(media, "x");
  // `main` is protected from a credential without `branch.protected`: a dry run is refused
  // there as the commit is (the write guard goes to the store), so the agent plans on a branch.
  ok(await local.call("branch.create", { projectId, txId: "01bbbbbbbbbbbbbbbbbbbbbbbb", author: "test", from: "main", name: "work" }));
  const branch = ok<{ branches: Array<{ id: string; name: string }> }>(await local.call("branch.list", { projectId })).branches.find((b) => b.name === "work")!.id;
  const seen: unknown[] = [];
  // The real commit's publication is awaited as it arrives, not polled for (#1024).
  let published!: () => void;
  const firstSeen = new Promise<void>((r) => (published = r));
  // The branch's head is its own `branch` record, rev 1 (forked at 0): subscribe after it.
  local.stream("ops.subscribe", { projectId, branch, fromRev: 1, generation: await generationOf(local, projectId, branch) }, (v) => {
    seen.push(v);
    published();
  });

  const reader = await agentWith(["server.read", "project.read"], projectId);
  const onMain = tx("01dryrun000000000000000000", 0, [addAsset("$a", "a.mov")]);
  expect(code(await reader.call("tx.commit", { projectId, tx: onMain, generation: await generationOf(reader, projectId), dryRun: true }))).toBe("BRANCH_PROTECTED");
  const t: Record<string, unknown> = { ...onMain, branch };
  const generation = await generationOf(reader, projectId, branch);
  const planned = ok<{ rev: number; tx: { txId: string }; bindings: Record<string, string> }>(await reader.call("tx.commit", { projectId, tx: t, generation, dryRun: true }));
  expect(planned.rev).toBe(2);
  expect(planned.tx.txId).toBe(t.txId);
  expect(planned.bindings.$a).toMatch(/^a1_[a-z0-9]+$/);
  expect(planned).not.toHaveProperty("deduped");
  // A real commit still needs `project.write`.
  expect(code(await reader.call("tx.commit", { projectId, tx: t, generation }))).toBe("SCOPE_DENIED");
  expect(code(await reader.call("tx.commit", { projectId, tx: t, generation, dryRun: false }))).toBe("SCOPE_DENIED");

  // Nothing kept: the head is where it was, and subscribers saw nothing.
  expect(ok<{ rev: number }>(await local.call("snapshot.get", { projectId, branch })).rev).toBe(1);
  await new Promise((r) => setTimeout(r, 200));
  expect(seen).toEqual([]);

  const writer = await agentWith(["server.read", "project.read", "project.write"], projectId);
  const real = ok<{ rev: number; bindings: Record<string, string> }>(await writer.call("tx.commit", { projectId, tx: t, generation }));
  expect(real.rev).toBe(2);
  expect(real.bindings).toEqual(planned.bindings);
  await firstSeen;
  expect(seen.length).toBe(1);
  expect(seen[0]).toMatchObject({ rev: 2, tx: { txId: t.txId }, bindings: planned.bindings });
  expect(ok<{ rev: number }>(await local.call("snapshot.get", { projectId, branch })).rev).toBe(2);

  // #617: a plan of the committed txId (by its author: another's is IDEM_KEY_REUSED) answers
  // that commit, marked `deduped: true`; the commit's own retry is answered from the log unmarked.
  expect(code(await reader.call("tx.commit", { projectId, tx: t, generation, dryRun: true }))).toBe("IDEM_KEY_REUSED");
  const again = ok<{ rev: number; bindings: Record<string, string>; deduped?: boolean }>(await writer.call("tx.commit", { projectId, tx: t, generation, dryRun: true }));
  expect(again).toMatchObject({ rev: 2, tx: { txId: t.txId }, bindings: planned.bindings, deduped: true });
  const retried = ok<{ rev: number }>(await writer.call("tx.commit", { projectId, tx: t, generation }));
  expect(retried.rev).toBe(2);
  expect(retried).not.toHaveProperty("deduped");
});

test("a_plan_with_expect_rev_refuses_a_moved_head (7G Decision 6), as the commit would", async () => {
  const local = await connect("local");
  const dir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  writeFileSync(join(dir, "a.mov"), "x");
  writeFileSync(join(dir, "b.mov"), "x");
  const generation = await generationOf(local, projectId);
  ok(await local.call("tx.commit", { projectId, tx: tx("01cccccccccccccccccccccccc", 0, [addAsset("$a", "a.mov")]), generation }));
  const stale = tx("01dddddddddddddddddddddddd", 0, [addAsset("$b", "b.mov")]);
  const refused = await local.call("tx.commit", { projectId, tx: stale, generation, expectRev: 0, dryRun: true });
  expect(code(refused)).toBe("CONFLICT");
  expect(refused.ok ? undefined : refused.error.details).toMatchObject({ reason: "headMoved", expected: 0, head: 1 });
  const planned = ok<{ rev: number }>(await local.call("tx.commit", { projectId, tx: { ...stale, baseRev: 1 }, generation, expectRev: 1, dryRun: true }));
  expect(planned.rev).toBe(2);
  expect(ok<{ rev: number }>(await local.call("snapshot.get", { projectId, branch: "main" })).rev).toBe(1);
});

test("a_commit_with_expect_rev_refuses_a_moved_head end to end (7G Decision 6): the wire carries it to the store", async () => {
  const local = await connect("local");
  const dir = join(tmp, "Q");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "Q", rate: "30" })).projectId;
  writeFileSync(join(dir, "a.mov"), "x");
  writeFileSync(join(dir, "b.mov"), "x");
  const generation = await generationOf(local, projectId);
  ok(await local.call("tx.commit", { projectId, tx: tx("01eeeeeeeeeeeeeeeeeeeeeeee", 0, [addAsset("$a", "a.mov")]), generation }));
  // Without `expectRev` the stale tx would rebase and land; with it the store refuses the moved head.
  const stale = tx("01ffffffffffffffffffffffff", 0, [addAsset("$b", "b.mov")]);
  const refused = await local.call("tx.commit", { projectId, tx: stale, generation, expectRev: 0 });
  expect(code(refused)).toBe("CONFLICT");
  expect(refused.ok ? undefined : refused.error.details).toMatchObject({ reason: "headMoved", expected: 0, head: 1 });
  expect(ok<{ rev: number }>(await local.call("snapshot.get", { projectId, branch: "main" })).rev).toBe(1);
  const landed = ok<{ rev: number }>(await local.call("tx.commit", { projectId, tx: stale, generation, expectRev: 1 }));
  expect(landed.rev).toBe(2);
});
