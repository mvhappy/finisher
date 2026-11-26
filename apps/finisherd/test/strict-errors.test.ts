// Writers are strict in tests (arch D51, #323 Task 3): with `FIN_STRICT_ERRORS=1` the protocol's
// one encode point checks every error a frame carries against the error catalogue and turns a
// frame holding a refused one into its request's `INTERNAL` failure naming the code, the path and
// the reason. Each way an error reaches the wire is its own case. The HTTP front's answers are
// checked the same way (#705). Off (production), an error is sent as raised. Either way each
// error sent carries its catalogue class (`wireJson`, #323 Task 3b), stamped after the check.
import { mkdtempSync, rmSync } from "node:fs";
import { createServer, request, type Server } from "node:http";
import type { AddressInfo } from "node:net";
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
import { makeFront, type Route } from "../src/http/front.ts";
import { loopbackPolicy } from "../src/http/policy.ts";
import { makeFinProtocol, strictFrame } from "../src/protocol.ts";
import { refusedErrors, strictAnswer, wireJson } from "../src/strict-errors.ts";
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
  // A code the catalogue does not list (#100, #669: refused in strict mode).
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

  // #100, #669: every code sent has a row, so none falls back to `internal` unseen.
  test("a code the catalogue does not list is refused", async () => {
    const exit = await call("strict", "test.unknown", {});
    expect(errorOf(exit)).toMatchObject({ code: "INTERNAL" });
    expect(refusals(exit)[0]).toMatchObject({ code: "A_PLUGINS_OWN_CODE", path: "$.exit.cause[0].error.code", reason: expect.stringContaining("no catalogue row") });
    expect(errorOf(exit)?.message).toMatch(/^an error's code has no catalogue row \(FIN_STRICT_ERRORS\): A_PLUGINS_OWN_CODE at /);
    expect(errorOf(await call("lax", "test.unknown", {}))).toMatchObject({ code: "A_PLUGINS_OWN_CODE", details: UNDECLARED });
  });

  // #323 Task 3b: every error a frame carries is stamped with its row's class, after the check.
  test("every error sent carries its class: a failure, a stream's, a nested one, a substituted INTERNAL", async () => {
    expect(errorOf(await call("lax", "test.reject", { ok: true }))).toMatchObject({ code: "LIBRARY_ID_TAKEN", class: "validation" });
    const data = await call("lax", "test.data", {});
    expect(data.ok && (data.value as { job: { error: unknown } }).job.error).toMatchObject({ code: "LIBRARY_ID_TAKEN", class: "validation" });
    expect(errorOf((await stream("lax", { node: false })).exit)).toMatchObject({ code: "WATCH_LAGGING", class: "unavailable" });
    expect((await stream("lax", { node: true })).values).toMatchObject([{ type: "turnFailed", error: { code: "REV_GAP", class: "conflict" } }]);
    expect(errorOf(await call("strict", "test.reject", { ok: false }))).toMatchObject({ code: "INTERNAL", class: "internal" });
    // A code the catalogue does not list gets none (a reader takes it as internal).
    expect(errorOf(await call("lax", "test.unknown", {}))).not.toHaveProperty("class");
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
    // A code with no row is refused wherever it sits, a warning's too.
    expect(refusedErrors({ warnings: [asData("NO_SUCH_CODE", {})] })).toMatchObject([{ code: "NO_SUCH_CODE", path: "$.warnings[0].code" }]);
    expect(refusedErrors({ a: [{ warnings: [asData("REV_GAP", { have: 1, got: 2, more: 3 })] }] })).toMatchObject([{ code: "REV_GAP", path: "$.a[0].warnings[0].details" }]);
    // Not an error: no message, or a code outside the grammar.
    expect(refusedErrors({ code: "REV_GAP", details: {} })).toEqual([]);
    expect(refusedErrors({ code: "rev_gap", message: "m", details: [] })).toEqual([]);
  });
});

// #323 Task 3b: the stamp as text, the one function every frame and HTTP body goes through.
describe("wireJson", () => {
  test("stamps each error with its row's class, in a copy: the value itself is unchanged", () => {
    const row = { id: "j1", state: "failed", error: asData("REV_GAP", {}), itemErrors: [{ item: "a", error: asData("CONFLICT", {}) }] };
    const frame = { _tag: "Chunk", values: [{ job: row }, { type: "turnFailed", error: asData("WATCH_LAGGING", {}) }] };
    const before = JSON.stringify(frame);
    expect(JSON.parse(wireJson(frame))).toEqual({
      _tag: "Chunk",
      values: [
        { job: { ...row, error: { ...row.error, class: "conflict" }, itemErrors: [{ item: "a", error: { ...asData("CONFLICT", {}), class: "conflict" } }] } },
        { type: "turnFailed", error: { ...asData("WATCH_LAGGING", {}), class: "unavailable" } },
      ],
    });
    expect(JSON.stringify(frame)).toBe(before);
    expect(row.error).not.toHaveProperty("class");
  });

  test("a warnings list's entries, a code the catalogue does not list and a non-error are not stamped", () => {
    const value = { warnings: [asData("CONFLICT", {})], refusals: [asData("CONFLICT", {})], plugin: asData("A_PLUGINS_OWN_CODE", {}), other: { code: "CONFLICT" } };
    expect(JSON.parse(wireJson(value))).toEqual({ ...value, refusals: [{ ...asData("CONFLICT", {}), class: "conflict" }] });
  });

  test("this reader's own row wins over a class already on the error", () => {
    expect(JSON.parse(wireJson({ error: { ...asData("CONFLICT", {}), class: "unavailable" } }))).toEqual({ error: { ...asData("CONFLICT", {}), class: "conflict" } });
  });

  test("a code the catalogue does not list gets no class, even one it arrives with (arch §19)", () => {
    const value = { error: { code: "NEWER", message: "m", class: "unavailable" } };
    expect(JSON.parse(wireJson(value))).toEqual({ error: { code: "NEWER", message: "m" } });
    expect(value.error.class).toBe("unavailable");
  });

  test("a frame with no code of the grammar is plain JSON.stringify output", () => {
    for (const v of [
      { error: { code: "lowercase", message: "m", class: "usage" } },
      { error: { message: "m", class: "usage" } },
      { text: 'a "code":"REV_GAP" and a "message":"m" in a string' },
    ]) expect(wireJson(v)).toBe(JSON.stringify(v));
  });

  test("text with no error in it is JSON.stringify's", () => {
    for (const v of [{ a: 1, message: "m" }, [1, "x"], "s", null, { code: "lower", message: "m" }]) expect(wireJson(v)).toBe(JSON.stringify(v));
  });
});

// #705: the HTTP front's error bodies, thrown by a route or answered by one (as `/pair/*`'s 429).
describe("strict errors on the HTTP front", () => {
  const servers: Server[] = [];
  afterAll(async () => {
    for (const s of servers.splice(0)) await new Promise((r) => s.close(r));
  });

  const routes: Record<string, Route> = {
    "POST /undeclared": async () => {
      throw finErrorRaw("LIBRARY_ID_TAKEN", "taken", UNDECLARED);
    },
    "POST /typed": async () => {
      throw finError("LIBRARY_ID_TAKEN", "taken", { id: "lib" }, "pick another id");
    },
    "POST /open": async () => {
      throw finError("DPOP_NONCE", "a fresh nonce is needed", { any: ["field"] });
    },
    // An `Open` row's details must still be an object.
    "POST /answered": async () => ({ status: 429, headers: { "Retry-After": "3" }, body: { error: { code: "PAIRING_RATE_LIMITED", message: "slow down", details: "not an object" } } }),
  };

  async function front(strictErrors: boolean) {
    let port = 0;
    const server = createServer(makeFront(routes, loopbackPolicy(() => port, () => []), undefined, { strictErrors }));
    servers.push(server);
    await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
    port = (server.address() as AddressInfo).port;
    return (path: string) =>
      new Promise<{ status: number; retryAfter: unknown; body: { error: { code: string; message: string; details: unknown; fix?: string } } }>((resolve, reject) => {
        const req = request({ host: "127.0.0.1", port, method: "POST", path, headers: { host: `127.0.0.1:${port}`, "content-type": "application/json" } }, (res) => {
          let text = "";
          res.setEncoding("utf8");
          res.on("data", (d: string) => (text += d));
          res.on("end", () => resolve({ status: res.statusCode ?? 0, retryAfter: res.headers["retry-after"], body: JSON.parse(text) }));
        });
        req.on("error", reject);
        req.end("{}");
      });
  }

  test("an error with undeclared details is refused as INTERNAL with the code, path and reason", async () => {
    const call = await front(true);
    const got = await call("/undeclared");
    expect(got.status).toBe(500);
    expect(got.body.error.code).toBe("INTERNAL");
    expect(got.body.error.message).toMatch(/FIN_STRICT_ERRORS/);
    const [r] = (got.body.error.details as { strict: Array<{ code: string; path: string; reason: string }> }).strict;
    expect(r).toMatchObject({ code: "LIBRARY_ID_TAKEN", path: "$.error.details" });
    expect(r!.reason).toMatch(/extra/);
    // A route's own answer is checked too.
    const answered = await call("/answered");
    expect([answered.status, answered.body.error.code, answered.retryAfter]).toEqual([500, "INTERNAL", undefined]);
    expect((answered.body.error.details as { strict: unknown[] }).strict).toMatchObject([{ code: "PAIRING_RATE_LIMITED", path: "$.error.details" }]);
  });

  test("a typed error with declared details and an Open row's error go out unchanged, with their class", async () => {
    const call = await front(true);
    expect(await call("/typed")).toMatchObject({ status: 500, body: { error: { code: "LIBRARY_ID_TAKEN", details: { id: "lib" }, fix: "pick another id", class: "validation" } } });
    expect((await call("/undeclared")).body.error).toMatchObject({ code: "INTERNAL", class: "internal" });
    expect((await call("/answered")).body.error).toMatchObject({ code: "INTERNAL", class: "internal" });
    expect(await call("/open")).toMatchObject({ status: 401, body: { error: { code: "DPOP_NONCE", details: { any: ["field"] } } } });
  });

  test("off (production), the body goes out as raised", async () => {
    const call = await front(false);
    expect(await call("/undeclared")).toMatchObject({ status: 500, body: { error: { code: "LIBRARY_ID_TAKEN", message: "taken", details: UNDECLARED } } });
    expect(await call("/answered")).toMatchObject({ status: 429, retryAfter: "3", body: { error: { code: "PAIRING_RATE_LIMITED", details: "not an object", class: "unavailable" } } });
  });

  test("strictAnswer logs each refusal and leaves a clean answer as it is", () => {
    const lines: string[] = [];
    const bad = { status: 429, headers: { "Retry-After": "3" }, body: { error: asData("REV_GAP", {}) } };
    const out = strictAnswer(bad, (l) => void lines.push(l));
    expect(out).toMatchObject({ status: 500, body: { error: { code: "INTERNAL", details: { strict: [{ code: "REV_GAP", path: "$.error.details" }] } } } });
    expect(out.headers).toBeUndefined();
    expect(lines).toEqual([expect.stringMatching(/^finisherd: FIN_STRICT_ERRORS: REV_GAP at \$\.error\.details: /)]);
    const fine = { status: 409, body: { error: asData("CONFLICT", {}) } };
    expect(strictAnswer(fine, () => expect.fail("nothing to log"))).toBe(fine);
    const empty = { status: 404 };
    expect(strictAnswer(empty, () => expect.fail("nothing to log"))).toBe(empty);
  });
});
