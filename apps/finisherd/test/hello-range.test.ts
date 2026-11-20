// The client's protocol range in the hello (arch D39, #299): the highest version both speak, or
// the server's range and a refused prove when they do not meet.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { b64u, nonce } from "../src/auth/crypto.ts";
import { Handshake } from "../src/auth/handshake.ts";
import type { Keys } from "../src/auth/keys.ts";
import type { Audit } from "../src/control/audit.ts";
import { Connections } from "../src/connections.ts";
import { hello, NdjsonClient, ok, prove, keyOf, type RunningServer, startServer } from "./support/ndjson-client.ts";

const ENDPOINT = "/sd/run/fin.sock";

const errorOf = (exit: Exit.Exit<unknown, FinError>) => (Exit.isFailure(exit) ? (Exit.findErrorOption(exit) as { value?: FinError }).value : undefined);

function rig(protocol?: { min: number; max: number }) {
  const audited: unknown[] = [];
  const audit = { append: (e: unknown) => void audited.push(e) } as unknown as Audit;
  const keys = { local: Buffer.alloc(32, 1), console: Buffer.alloc(32, 2) } as unknown as Keys;
  const handshake = new Handshake({ keys, envId: "01env", audit, ...(protocol === undefined ? {} : { protocol }) });
  const connections = new Connections("socket", () => ENDPOINT);
  connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
  const helloOf = (req: object) => Effect.runSync(handshake.hello(connections.get(1), ENDPOINT, { clientNonce: b64u.encode(nonce()), ...req }));
  const proveOn = () => Effect.runSyncExit(handshake.prove(connections, 1, { mac: b64u.encode(Buffer.alloc(32)) }));
  return { helloOf, proveOn, audited, connections, handshake };
}

describe("the hello's protocol range against a {2, 3} server", () => {
  test("hello_range_highest_common: a client range gets the highest version both speak", () => {
    const { helloOf } = rig({ min: 2, max: 3 });
    expect(helloOf({ protocol: { min: 2, max: 2 } }).protocolVersion).toBe(2);
    expect(helloOf({ protocol: { min: 2, max: 9 } }).protocolVersion).toBe(3);
  });

  test("hello_range_absent_is_two: a hello without a range speaks 2, whatever the server's newest", () => {
    const { helloOf, handshake, connections } = rig({ min: 2, max: 3 });
    expect(helloOf({}).protocolVersion).toBe(2);
    // Without a nonce, and on a connection that is gone, the version is still negotiated.
    expect(Effect.runSync(handshake.hello(connections.get(1), ENDPOINT, {})).protocolVersion).toBe(2);
    expect(Effect.runSync(handshake.hello(undefined, ENDPOINT, {})).protocolVersion).toBe(2);
  });
});

describe("a hello whose range does not meet the server's", () => {
  test("hello_range_disjoint_answers_the_server_range_and_no_handshake", () => {
    const { helloOf } = rig();
    const answer = helloOf({ protocol: { min: 3, max: 4 } });
    expect(answer).toEqual({ protocolVersion: 2, protocol: { min: 2, max: 2 } });
  });

  test("hello_range_inverted_does_not_meet", () => {
    const { helloOf } = rig();
    expect(helloOf({ protocol: { min: 2, max: 1 } }).protocol).toEqual({ min: 2, max: 2 });
  });

  test("hello_range_disjoint_prove_is_protocol_mismatch_unaudited_and_counted", () => {
    const { helloOf, proveOn, audited, connections } = rig();
    helloOf({ protocol: { min: 3, max: 4 } });
    const exit = proveOn();
    expect(Exit.isFailure(exit)).toBe(true);
    const error = errorOf(exit);
    expect(error?.code).toBe("PROTOCOL_MISMATCH");
    expect(error?.details).toEqual({ serverRange: { min: 2, max: 2 }, clientRange: { min: 3, max: 4 } });
    expect(audited).toEqual([]);
    expect(connections.get(1)?.failures).toBe(1);
  });

  test("hello_range_a_later_meeting_hello_clears_the_mismatch", () => {
    const { helloOf, proveOn } = rig();
    helloOf({ protocol: { min: 3, max: 4 } });
    helloOf({ protocol: { min: 2, max: 3 } });
    const exit = proveOn();
    expect(errorOf(exit)?.code).toBe("UNAUTHENTICATED");
  });
});

describe("the hello's range on a real server", () => {
  let tmp: string;
  let serverData: string;
  let server: RunningServer;
  const open: NdjsonClient[] = [];
  const connect = async () => {
    const c = await NdjsonClient.connect(server.info.socket);
    open.push(c);
    return c;
  };

  beforeAll(async () => {
    tmp = mkdtempSync(join(tmpdir(), "finisherd-hello-range-"));
    serverData = join(tmp, "sd");
    server = await startServer(serverData);
  });

  afterAll(async () => {
    await Promise.all(open.map((c) => c.close().catch(() => undefined)));
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  test("hello_range_wire: a range is accepted and a disjoint one refused at the prove", async () => {
    const c = await connect();
    const { exit } = await hello(c, { protocol: { min: 2, max: 5 } } as never);
    expect(ok<{ protocolVersion: number }>(exit).protocolVersion).toBe(2);
    expect(ok(await prove(await connect(), server.info, keyOf(serverData)))).toHaveProperty("principal");

    const d = await connect();
    const answer = ok<Record<string, unknown>>((await hello(d, { protocol: { min: 3, max: 3 } } as never)).exit);
    expect(answer).toMatchObject({ protocolVersion: 2, protocol: { min: 2, max: 2 } });
    expect(answer).not.toHaveProperty("serverNonce");
    const refused = await d.call("auth.prove", { mac: b64u.encode(Buffer.alloc(32)) });
    expect(refused.ok ? "" : refused.error.code).toBe("PROTOCOL_MISMATCH");
  });
});
