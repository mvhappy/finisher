// CTRL-2: the console opens finisherd's Windows pipe natively at the identification level. This
// machine is not Windows: the open-path choice, the flags the binding passes to `CreateFileW`,
// and the stream over a fake native pipe are checked here; the real open needs Windows.
import { randomBytes } from "node:crypto";
import { PipeClient, PipeServer, pipeClientOpenFlags } from "@finisher/fin-node";
import { describe, expect, test } from "vitest";
import { NdjsonClient } from "../src/console/ndjson.ts";
import { type NativePipe, openNativePipe, pipeDuplex, usesNativePipe } from "../src/console/pipe-client.ts";

const SECURITY_SQOS_PRESENT = 0x0010_0000;
const SECURITY_IDENTIFICATION = 0x0001_0000;
const LEVEL_MASK = 0x0003_0000;

/** A native pipe whose server answers each line with `reply(line)`, and can hang up. */
function fakePipe(reply: (line: string) => string) {
  const queue: Array<Buffer | null> = [];
  const waiting: Array<(b: Buffer | null) => void> = [];
  let closed = 0;
  const deliver = (b: Buffer | null) => {
    const w = waiting.shift();
    if (w === undefined) queue.push(b);
    else w(b);
  };
  const pipe: NativePipe = {
    read: () => (queue.length > 0 ? Promise.resolve(queue.shift()!) : new Promise((r) => waiting.push(r))),
    write: async (data) => {
      for (const line of Buffer.from(data).toString("utf8").split("\n").filter(Boolean)) deliver(Buffer.from(`${reply(line)}\n`));
    },
    close: () => {
      closed++;
      deliver(null);
    },
  };
  return { pipe, hangUp: () => deliver(null), closed: () => closed };
}

describe("the console's pipe client (CTRL-2)", () => {
  test("a named pipe on win32 opens natively; everything else through node:net", () => {
    expect(usesNativePipe("\\\\.\\pipe\\finisher-01abc", "win32")).toBe(true);
    expect(usesNativePipe("\\\\?\\pipe\\finisher-01abc", "win32")).toBe(true);
    expect(usesNativePipe("\\\\.\\PIPE\\finisher-01abc", "win32")).toBe(true);
    expect(usesNativePipe("\\\\.\\pipe\\finisher-01abc", "linux")).toBe(false);
    expect(usesNativePipe("/run/user/1000/finisher/finisherd.sock", "linux")).toBe(false);
    expect(usesNativePipe("/run/user/1000/finisher/finisherd.sock", "win32")).toBe(false);
    expect(usesNativePipe({ host: "127.0.0.1", port: 7311 }, "win32")).toBe(false);
  });

  test("the binding opens at the identification level, never impersonation", () => {
    const { access, flags } = pipeClientOpenFlags();
    expect(flags & SECURITY_SQOS_PRESENT).toBe(SECURITY_SQOS_PRESENT);
    expect(flags & LEVEL_MASK).toBe(SECURITY_IDENTIFICATION);
    // GENERIC_READ | FILE_WRITE_DATA, never FILE_CREATE_PIPE_INSTANCE (FILE_APPEND_DATA).
    expect(access >>> 0).toBe((0x8000_0000 | 0x2) >>> 0);
    expect(access & 0x4).toBe(0);
  });

  test.skipIf(process.platform === "win32")("off Windows the native client refuses: PIPE_UNSUPPORTED", () => {
    let code: string | undefined;
    try {
      new PipeClient("\\\\.\\pipe\\finisher-test", 1);
    } catch (e) {
      code = (e as { code?: string }).code;
    }
    expect(code).toBe("PIPE_UNSUPPORTED");
  });

  test("the stream carries NDJSON both ways and closes when either end does", async () => {
    const f = fakePipe((line) => JSON.stringify({ echo: JSON.parse(line) }));
    const d = pipeDuplex(f.pipe);
    d.setEncoding("utf8");
    const got: string[] = [];
    d.on("data", (s: string) => got.push(s));
    d.write(`${JSON.stringify({ n: 1 })}\n`);
    d.write(`${JSON.stringify({ n: 2 })}\n`);
    await new Promise((r) => setTimeout(r, 20));
    expect(got.join("")).toBe(`${JSON.stringify({ echo: { n: 1 } })}\n${JSON.stringify({ echo: { n: 2 } })}\n`);
    // Our end: `end` closes the native pipe, and the stream closes.
    const closed = new Promise<void>((r) => d.once("close", () => r()));
    d.end();
    await closed;
    expect(f.closed()).toBeGreaterThan(0);
    // The server's end: a hang-up closes the stream too (no half-open pipe).
    const g = fakePipe(() => "");
    const e = pipeDuplex(g.pipe);
    e.resume();
    const ended = new Promise<void>((r) => e.once("close", () => r()));
    g.hangUp();
    await ended;
    expect(e.closed).toBe(true);
  });

  test("a native read failure destroys the stream with it", async () => {
    const pipe: NativePipe = { read: () => Promise.reject(Object.assign(new Error("pipe I/O failed"), { code: "IO_ERROR" })), write: async () => {}, close: () => {} };
    const d = pipeDuplex(pipe);
    const err = new Promise<Error>((r) => d.once("error", r));
    d.resume();
    expect(((await err) as { code?: string }).code).toBe("IO_ERROR");
  });
});

describe("pipe failures reach the console's calls, not the process (CTRL-2 review)", () => {
  const unavailable = { ok: false, error: { code: "SERVER_UNAVAILABLE" } };
  const ioError = () => Object.assign(new Error("pipe I/O failed"), { code: "ERROR_BROKEN_PIPE" });

  test("a read that fails mid-call fails the open calls with SERVER_UNAVAILABLE", async () => {
    let failRead!: () => void;
    const pipe: NativePipe = {
      read: () => new Promise((_, reject) => (failRead = () => reject(ioError()))),
      write: async () => {},
      close: () => {},
    };
    const c = NdjsonClient.fromStream(pipeDuplex(pipe));
    const call = c.call("server.status", {});
    await new Promise((r) => setTimeout(r, 10));
    failRead();
    expect(await call).toMatchObject(unavailable);
    await c.closed();
  });

  test("a write that fails (the server went away) fails the call with SERVER_UNAVAILABLE", async () => {
    const pipe: NativePipe = {
      read: () => new Promise(() => {}),
      write: () => Promise.reject(ioError()),
      close: () => {},
    };
    const c = NdjsonClient.fromStream(pipeDuplex(pipe));
    expect(await c.call("server.status", {})).toMatchObject(unavailable);
    await c.closed();
    // Closing a client whose stream already failed resolves.
    await c.close();
  });
});

// Windows validation (CTRL-2): the native client against fin-node's own listener.
describe.runIf(process.platform === "win32")("the native pipe client on Windows", () => {
  test("connects to the listener, passes its identity check, and carries bytes both ways", async () => {
    const name = `\\\\.\\pipe\\finisher-ctrl2-${randomBytes(6).toString("hex")}`;
    const server = new PipeServer(name);
    try {
      const connected = new Promise<{ id: number; sid: string }>((resolve) =>
        server.onEvent((e) => {
          if (e.type === "connection") resolve(e);
        }),
      );
      const d = await openNativePipe(name);
      d.setEncoding("utf8");
      const c = await connected;
      expect(c.sid).toBe(server.userSid);
      d.write("ping\n");
      expect(String(await server.read(c.id))).toBe("ping\n");
      const got = new Promise<string>((r) => d.once("data", (s: string) => r(s)));
      await server.write(c.id, Buffer.from("pong\n"));
      expect(await got).toBe("pong\n");
      const closed = new Promise<void>((r) => d.once("close", () => r()));
      server.close(c.id);
      await closed;
    } finally {
      server.shutdown();
    }
  });

  test("a name nobody listens on is PIPE_NOT_FOUND", () => {
    let code: string | undefined;
    try {
      new PipeClient(`\\\\.\\pipe\\finisher-ctrl2-none-${randomBytes(6).toString("hex")}`, 10);
    } catch (e) {
      code = (e as { code?: string }).code;
    }
    expect(code).toBe("PIPE_NOT_FOUND");
  });
});
