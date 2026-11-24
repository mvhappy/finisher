// Writers are strict in tests (arch D51, #323 Task 3): with `FIN_STRICT_ERRORS=1` the protocol's
// one encode point checks every error a frame carries against the error catalogue and turns a
// frame holding a refused one into its request's `INTERNAL` failure naming the code, the path and
// the reason. Each way an error reaches the wire is its own case. Off (production), an error is
// sent as raised.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as NodeSocketServer from "@effect/platform-node/NodeSocketServer";
import { FinError } from "@finisher/contracts";
import { Effect, Fiber, Layer, Schema, Stream } from "effect";
import { Rpc, RpcGroup, RpcSerialization, RpcServer } from "effect/rpc";
import { SocketServer } from "effect/socket/SocketServer";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { Connections } from "../src/connections.ts";
import { finError, finErrorRaw } from "../src/errors.ts";
import { makeFinProtocol, strictFrame } from "../src/protocol.ts";
import { refusedErrors } from "../src/strict-errors.ts";
import { type Exit, NdjsonClient } from "./support/ndjson-client.ts";

const WIN = process.platform === "win32";

/** `LIBRARY_ID_TAKEN` is typed `{id}`: `extra` is a field it does not declare. */
const UNDECLARED = { id: "lib", extra: 1 };
const asData = (code: string, details: unknown) => ({ code, message: "m", details });

const Group = RpcGroup.make(
  Rpc.make("test.reject", { payload: Schema.Struct({ ok: Schema.Boolean }), success: Schema.Unknown, error: FinError }),
  Rpc.make("test.data", { payload: Schema.Struct({}), success: Schema.Unknown, error: FinError }),
  Rpc.make("test.relay", { payload: Schema.Struct({ code: Schema.String }), success: Schema.Unknown, error: FinError }),
  Rpc.make("test.stream", { payload: Schema.Struct({ node: Schema.Boolean }), success: Schema.Unknown, error: FinError, stream: true }),
  Rpc.make("test.unknown", { payload: Schema.Struct({}), success: Schema.Unknown, error: FinError }),
);

const handlers = Group.toLayer({
  // A handler rejecting with details its code does not declare (or with declared ones).
  "test.reject": ({ ok }) => Effect.fail(ok ? finError("LIBRARY_ID_TAKEN", "taken", { id: "lib" }, "pick another id") : finErrorRaw("LIBRARY_ID_TAKEN", "taken", UNDECLARED)),
  // An error constructed and returned as data: a job row's `FinErrorData`.
  "test.data": () => Effect.succeed({ job: { id: "j1", state: "failed", error: asData("LIBRARY_ID_TAKEN", UNDECLARED) } }),
  // A relayed error: its code known only at run time.
  "test.relay": ({ code }) => Effect.fail(finErrorRaw(code, "relayed", UNDECLARED)),
  // A stream failure after a value, or a value holding a `turnFailed` node's error.
  "test.stream": ({ node }) =>
    node
      ? Stream.make({ type: "turnFailed", error: asData("REV_GAP", { have: 1 }) })
      : Stream.concat(Stream.make({ seq: 1 }), Stream.fail(finErrorRaw("WATCH_LAGGING", "lagging", "not an object"))),
  // A code the catalogue does not list is not checked.
  "test.unknown": () => Effect.fail(finErrorRaw("A_PLUGINS_OWN_CODE", "m", UNDECLARED)),
});

/** An in-process server over `Group`; `strictErrors` as given. */
async function serve(strictErrors: boolean, path: string): Promise<Fiber.Fiber<unknown, unknown>> {
  const connections = new Connections("socket", () => path);
  const layer = RpcServer.layer(Group).pipe(
    Layer.provide(handlers),
    Layer.provide(Layer.effect(RpcServer.Protocol)(makeFinProtocol(Group, connections, { strictErrors }))),
    Layer.provide(Layer.effect(SocketServer)(NodeSocketServer.make({ path }))),
    Layer.provide(RpcSerialization.layerNdjson),
  );
  const fiber = Effect.runFork(Layer.launch(layer));
  for (let i = 0; i < 200; i++) {
    try {
      await (await NdjsonClient.connect(path)).close();
      return fiber;
    } catch {
      await new Promise((r) => setTimeout(r, 10));
    }
  }
  throw new Error("the in-process server did not listen");
}

const errorOf = (exit: Exit) => (exit.ok ? undefined : exit.error);

/** The strict failure's refusals, asserting the frame became one. */
function refusals(exit: Exit): Array<{ code: string; path: string; reason: string }> {
  const error = errorOf(exit);
  expect(error?.code, JSON.stringify(exit)).toBe("INTERNAL");
  expect(error?.message).toMatch(/FIN_STRICT_ERRORS/);
  return (error?.details as { strict: Array<{ code: string; path: string; reason: string }> }).strict;
}

describe("strict errors at the encode point", () => {
  let tmp: string;
  const fibers: Array<Fiber.Fiber<unknown, unknown>> = [];
  const paths = { strict: "", lax: "" };

  beforeAll(async () => {
    tmp = mkdtempSync(join(tmpdir(), "finisherd-strict-"));
    for (const k of ["strict", "lax"] as const) {
      paths[k] = WIN ? `\\\\.\\pipe\\finisherd-strict-${k}-${process.pid}` : join(tmp, `${k}.sock`);
      fibers.push(await serve(k === "strict", paths[k]));
    }
  });

  afterAll(async () => {
    for (const f of fibers) await Effect.runPromise(Fiber.interrupt(f));
    rmSync(tmp, { recursive: true, force: true });
  });

  const call = async (which: "strict" | "lax", tag: string, payload: unknown): Promise<Exit> => {
    const c = await NdjsonClient.connect(paths[which]);
    try {
      return await c.call(tag, payload);
    } finally {
      await c.close();
    }
  };

  const stream = async (which: "strict" | "lax", payload: unknown): Promise<{ values: unknown[]; exit: Exit }> => {
    const c = await NdjsonClient.connect(paths[which]);
    try {
      const values: unknown[] = [];
      const exit = await c.stream("test.stream", payload, (v) => values.push(v)).done;
      return { values, exit };
    } finally {
      await c.close();
    }
  };

  test("a handler rejecting with undeclared details fails with the code, path and reason", async () => {
    const [r] = refusals(await call("strict", "test.reject", { ok: false }));
    expect(r).toMatchObject({ code: "LIBRARY_ID_TAKEN", path: "$.exit.cause[0].error.details" });
    expect(r!.reason).toMatch(/extra/);
    // Declared details go out unchanged.
    expect(errorOf(await call("strict", "test.reject", { ok: true }))).toMatchObject({ code: "LIBRARY_ID_TAKEN", details: { id: "lib" }, fix: "pick another id" });
  });

  test("an error constructed and returned as data (a job row's error) is checked", async () => {
    const [r] = refusals(await call("strict", "test.data", {}));
    expect(r).toMatchObject({ code: "LIBRARY_ID_TAKEN", path: "$.exit.value.job.error.details" });
  });

  test("a relayed error (finErrorRaw) is checked by its code", async () => {
    expect(refusals(await call("strict", "test.relay", { code: "LIBRARY_ID_TAKEN" }))[0]?.code).toBe("LIBRARY_ID_TAKEN");
    // The same details under an untyped code are any object.
    expect(errorOf(await call("strict", "test.relay", { code: "CONFLICT" }))).toMatchObject({ code: "CONFLICT", details: UNDECLARED });
  });

  test("a stream failure is checked (an untyped code's details must be an object)", async () => {
    const { values, exit } = await stream("strict", { node: false });
    expect(values).toEqual([{ seq: 1 }]);
    const [r] = refusals(exit);
    expect(r).toMatchObject({ code: "WATCH_LAGGING" });
    expect(r!.reason).toMatch(/object/);
  });

  test("an error nested in a stream's value (a turnFailed node) is checked", async () => {
    const { values, exit } = await stream("strict", { node: true });
    expect(values).toEqual([]);
    expect(refusals(exit)[0]).toMatchObject({ code: "REV_GAP", path: "$.values[0].error.details" });
  });

  test("a code the catalogue does not list is not checked", async () => {
    expect(errorOf(await call("strict", "test.unknown", {}))).toMatchObject({ code: "A_PLUGINS_OWN_CODE", details: UNDECLARED });
  });

  test("off (production), an error is sent as raised", async () => {
    expect(errorOf(await call("lax", "test.reject", { ok: false }))).toMatchObject({ code: "LIBRARY_ID_TAKEN", details: UNDECLARED });
    expect((await call("lax", "test.data", {})).ok).toBe(true);
    expect(errorOf((await stream("lax", { node: false })).exit)).toMatchObject({ code: "WATCH_LAGGING", details: "not an object" });
  });
});

describe("strictFrame and refusedErrors", () => {
  test("every refusal is logged; a frame with no request id is sent unchanged", () => {
    const lines: string[] = [];
    const pong = { _tag: "Pong", error: asData("REV_GAP", {}) };
    expect(strictFrame(pong, (l) => void lines.push(l))).toBe(pong);
    expect(lines).toEqual([expect.stringMatching(/^finisherd: FIN_STRICT_ERRORS: REV_GAP at \$\.error\.details: /)]);
    const fine = { _tag: "Exit", requestId: "1", exit: { _tag: "Success", value: { warnings: [asData("CONFLICT", {})] } } };
    expect(strictFrame(fine, () => expect.fail("nothing to log"))).toBe(fine);
  });

  test("missing details are {}; warnings and nested errors are errors too", () => {
    expect(refusedErrors({ code: "LIBRARY_ID_TAKEN", message: "m" })).toMatchObject([{ path: "$.details" }]);
    expect(refusedErrors({ code: "CONFLICT", message: "m" })).toEqual([]);
    expect(refusedErrors({ a: [{ warnings: [asData("REV_GAP", { have: 1, got: 2, more: 3 })] }] })).toMatchObject([{ code: "REV_GAP", path: "$.a[0].warnings[0].details" }]);
    // Not an error: no message, or a code outside the grammar.
    expect(refusedErrors({ code: "REV_GAP", details: {} })).toEqual([]);
    expect(refusedErrors({ code: "rev_gap", message: "m", details: [] })).toEqual([]);
  });
});
