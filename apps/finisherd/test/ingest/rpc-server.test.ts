// Remote ingest, Task 5 over a running server: `ingest.*` is wired (`ingest/wiring.ts` from
// `server.ts`, `IngestTag` in the handlers' context), a paired device begins and inspects a session
// over its WebSocket, `server.hello` lists the RPCs (Task 8), and `local` is refused (Decision 5).
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { serve, StderrLogger } from "../../src/server.ts";
import { pairDevice } from "../support/device.ts";
import { connectProved, type ServerInfo } from "../support/ndjson-client.ts";
import type { WsClient } from "../support/ws-client.ts";

let tmp: string;
let roots: string;
let fiber: Fiber.Fiber<unknown, unknown> | undefined;
let server: { info: ServerInfo; serverData: string };
const clients: Array<{ close(): unknown }> = [];

beforeEach(async () => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-ingest-rpc-")));
  roots = join(tmp, "roots");
  mkdirSync(roots);
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  // No headroom, so the test does not depend on the free space of the machine it runs on.
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ server: { projectRoots: [roots], ingest: { reserveBytes: 0, reservePercent: 0 } } }));
  let ready!: (i: ServerInfo) => void;
  const info = new Promise<ServerInfo>((r) => (ready = r));
  fiber = Effect.runFork(serve({ serverData, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)));
  server = { info: await info, serverData };
});

afterEach(async () => {
  for (const c of clients.splice(0)) await c.close();
  if (fiber !== undefined) await Effect.runPromise(Fiber.interrupt(fiber));
  fiber = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

type Exit = { _tag: "Success"; value: Record<string, unknown> } | { _tag: "Failure"; cause: unknown };
const exitOf = async (ws: WsClient, tag: string, payload: unknown) => (await ws.call(tag, payload)).exit as Exit;
const codeOf = (e: Exit) => (e._tag === "Success" ? "ok" : (/"code":"([A-Z_]+)"/.exec(JSON.stringify(e.cause))?.[1] ?? "?"));
const valueOf = (e: Exit) => {
  if (e._tag !== "Success") throw new Error(JSON.stringify(e.cause));
  return e.value;
};

const begin = (projectId: string) => ({ projectId, name: "clip.mp4", bytes: 4096, contentHash: `blake3:${"1".repeat(64)}` });

describe("ingest.* over a server", () => {
  test("begin_by_device_answers_token (wired through server.ts)", async () => {
    const { device } = await pairDevice(server);
    const ws = await device.ws();
    clients.push(ws);
    const { projectId } = valueOf(await exitOf(ws, "project.create", { dir: join(roots, "P"), name: "P", rate: "30" })) as { projectId: string };
    const s = valueOf(await exitOf(ws, "ingest.begin", begin(projectId))) as { kind: string; session: string; token: string };
    expect(s.kind).toBe("session");
    expect(s.token).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(existsSync(join(server.serverData, "ingest", s.session, "data"))).toBe(true);
    expect(valueOf(await exitOf(ws, "ingest.status", { session: s.session }))).toEqual({ state: "open", offset: 0, bytes: 4096 });
    expect((valueOf(await exitOf(ws, "ingest.list", {})) as { sessions: unknown[] }).sessions).toHaveLength(1);
    expect(valueOf(await exitOf(ws, "ingest.cancel", { session: s.session }))).toEqual({ session: s.session, cancelled: true });
    expect(existsSync(join(server.serverData, "ingest", s.session))).toBe(false);
    expect(codeOf(await exitOf(ws, "ingest.status", { session: "01nosuchsession00000000000" }))).toBe("INGEST_NOT_FOUND");
  });

  test("local_is_refused_and_hello_lists_ingest", async () => {
    const local = await connectProved(server);
    clients.push(local);
    const exit = await local.call("ingest.list", {});
    expect(JSON.stringify(exit)).toContain("SCOPE_DENIED");
    const hello = JSON.stringify(await local.call("server.hello", { protocolVersion: 1 }));
    for (const tag of ["ingest.begin", "ingest.resume", "ingest.status", "ingest.list", "ingest.cancel"]) expect(hello, tag).toContain(`"${tag}"`);
  });
});
