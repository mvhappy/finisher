// The SDK against a fake host over real stdio (plan 8B Task 13): a bundled test plugin and the
// bundled `ts-tools` example run as `node` processes, the permission one under the flags the
// `node` runtime uses (`apps/finisherd/src/plugins/host/node-runtime.ts`).
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { build as buildExample } from "../../../examples/plugins/ts-tools/build.mjs";
import { CANCEL_GRACE_MS, ENVELOPE_VERSION, MAX_LINE_BYTES, PLUGIN_PROTOCOL, type HookRequest, type PluginDefinition, SDK_MINOR, toHookOut } from "../src/index.ts";
import { bundle } from "../tools/bundle.mjs";
import { commandJob, context, FakeHost, hookJob } from "./fake-host.ts";

let tmp: string;
let pkg: string;
let probe: string;
let hooked: string;
let example: string;
const hosts: FakeHost[] = [];

beforeAll(() => {
  // Resolved, as finisherd resolves its server data (`main.ts`) and `--plugin-dir` (`dev.ts`):
  // Node's permission model realpaths `main`, so a grant under macOS's `/tmp` link is denied.
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-sdk-")));
  pkg = join(tmp, "pkg");
  probe = join(pkg, "dist", "probe.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "probe-plugin.ts"), outfile: probe });
  hooked = join(pkg, "dist", "hooked.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "hook-plugin.ts"), outfile: hooked });
  example = buildExample();
});

afterEach(() => {
  for (const h of hosts.splice(0)) h.kill();
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

function host(main: string, ...extra: string[]): FakeHost {
  const h = new FakeHost([main, ...extra]);
  hosts.push(h);
  return h;
}

/** A host whose plugin gets `env` added (the handles' roots). */
function host2(args: ReadonlyArray<string>, env: Record<string, string>): FakeHost {
  const h = new FakeHost(args, env);
  hosts.push(h);
  return h;
}

/** The `node` runtime's flags (`nodeArgs`): read the package, read and write its temp. */
function confined(main: string, dir: string, warm: boolean): FakeHost {
  const t = join(tmp, "key-tmp");
  mkdirSync(t, { recursive: true });
  const flags = ["--permission", `--allow-fs-read=${dir}`, `--allow-fs-read=${t}`, `--allow-fs-write=${t}`, main];
  return host(flags[0]!, ...flags.slice(1), ...(warm ? ["--warm"] : []));
}

describe("the envelope", () => {
  test("hello is v 1, minor 0, plugin protocol 1.0, the command kind and no envelope hash", async () => {
    const cold = host(probe);
    const warm = host(probe, "--warm");
    for (const [h, isWarm] of [[cold, false], [warm, true]] as const) {
      const hello = await h.next();
      expect(hello).toEqual({ v: ENVELOPE_VERSION, t: "hello", seq: 1, minor: SDK_MINOR, role: "worker", family: "plugin", kinds: [{ kind: "plugin.command", version: 1 }], warm: isWarm, pid: h.child.pid, plugin: { protocol: "1.0" } });
      expect([ENVELOPE_VERSION, SDK_MINOR, PLUGIN_PROTOCOL]).toEqual([1, 0, "1.0"]);
      expect(hello).not.toHaveProperty("envelope");
    }
  });

  test("a cold process serves one job and exits without ready", async () => {
    const h = host(probe);
    const job = commandJob("echo", { a: 1 });
    const out = await h.run(job);
    expect(out).toMatchObject({ t: "result", job: job.id, value: { kind: "data", value: { args: { a: 1 }, run: { command: "echo", rev: 7, project: "p1", branch: "main" }, context: context() } } });
    expect(await h.exited).toBe(0);
    expect(h.got.map((m) => m.t)).toEqual(["hello", "result"]);
    expect(h.problems).toEqual([]);
  });

  test("a trailing --warm sends ready after each job and serves the next", async () => {
    const h = host(probe, "--warm");
    for (const n of [1, 2]) {
      const job = commandJob("echo", { n });
      const from = h.got.length;
      await h.run(job);
      const ready = await h.next((m) => m.t === "ready", from);
      expect(h.got.indexOf(ready)).toBe(h.got.indexOf(await h.outcome(job.id)) + 1);
    }
    expect(h.child.exitCode).toBeNull();
    h.send({ t: "shutdown" });
    expect(await h.exited).toBe(0);
    expect(h.problems).toEqual([]);
  });

  test("a tx result is a CommandOut of kind tx", async () => {
    const h = host(probe);
    const out = await h.run(commandJob("ops"));
    expect(out).toMatchObject({ t: "result", value: { kind: "tx", ops: [{ op: "marker.remove", marker: "mk1" }] } });
  });

  test("alive goes out at the start's aliveMs", async () => {
    const h = host(probe, "--warm");
    const job = commandJob("wait-cancel");
    h.start(job, 40);
    await h.next((m) => m.t === "alive");
    const first = h.got.findIndex((m) => m.t === "alive");
    await h.next((m) => m.t === "alive", first + 1);
    h.send({ t: "cancel", job: job.id, reason: "user" });
    await h.outcome(job.id);
  });

  test("alive goes out from hello at 5000 ms, before any start", { timeout: 20_000 }, async () => {
    const h = host(probe, "--warm");
    const hello = await h.next();
    const at = Date.now();
    await h.next((m) => m.t === "alive", 1, 8000);
    expect(Date.now() - at).toBeGreaterThanOrEqual(4500);
    expect(hello.t).toBe("hello");
  });

  test("each start resets the alive interval to its aliveMs", async () => {
    const h = host(probe, "--warm");
    const fast = commandJob("wait-cancel");
    h.start(fast, 30);
    await h.next((m) => m.t === "alive");
    h.send({ t: "cancel", job: fast.id, reason: "user" });
    await h.next((m) => m.t === "ready");
    const slow = commandJob("wait-cancel");
    h.start(slow, 60_000);
    await new Promise((r) => setTimeout(r, 50));
    const from = h.got.length;
    await new Promise((r) => setTimeout(r, 400));
    expect(h.got.slice(from).filter((m) => m.t === "alive")).toEqual([]);
    h.send({ t: "cancel", job: slow.id, reason: "user" });
    await h.outcome(slow.id);
  });

  test("an unknown host message type is not fatal, call-shaped or not; described once per type", async () => {
    const h = host(probe, "--warm");
    await h.next();
    h.send({ t: "future.thing", x: 1 });
    h.send({ t: "future.thing", x: 2 });
    h.send({ t: "future.call", id: 5, method: "plugin.ping", params: {} });
    h.send({ t: "attach", job: "j0", dirs: { job: "/j", tmp: "/j/t" } });
    const out = await h.run(commandJob("echo"));
    expect(out.t).toBe("result");
    expect(h.got.filter((m) => m.t !== "hello" && m.t !== "result" && m.t !== "ready" && m.t !== "alive")).toEqual([]);
    expect(h.stderr.filter((l) => l.includes("future.thing"))).toHaveLength(1);
  });

  test("a context with fields this SDK does not know works", async () => {
    const h = host(probe);
    const out = await h.run(commandJob("echo", {}, 7, { ...context(), future: 1, limits: { ...context().limits, later: 2 } }));
    expect(out.t).toBe("result");
  });

  test("hasFeature reads the context's announced features (arch D39, #300)", async () => {
    const h = host(probe);
    const out = await h.run(commandJob("features", {}, 7, { ...context(), features: ["call:log", "kind:commands"] }));
    expect(out).toMatchObject({ t: "result", value: { kind: "data", value: { log: true, frames: false } } });
    // An older host announces none: every id reads as missing.
    const older = host(probe);
    expect(await older.run(commandJob("features"))).toMatchObject({ t: "result", value: { kind: "data", value: { log: false, frames: false } } });
  });

  test("files by handle under the roots the spawn environment names (plugin protocol 1.0)", async () => {
    const t = join(tmp, "roots-tmp");
    mkdirSync(t, { recursive: true });
    const h = host2([probe], { FIN_PLUGIN_ROOT_PKG: pkg, FIN_PLUGIN_ROOT_TMP: t });
    const files = [{ name: "in/x", handle: "in", path: "x", mode: "read" as const, bytes: 1 }];
    const job = commandJob("files", { text: "héllo" });
    h.start(job, 5000, files);
    const out = await h.outcome(job.id);
    expect(out).toMatchObject({ t: "result", value: { kind: "data", value: { text: "héllo", list: [{ name: "note.txt", kind: "file" }], pkg: ["dist"], files } } });
    expect(readFileSync(join(t, "sub", "note.txt"), "utf8")).toBe("héllo");
    // A handle the job does not list, and one listed without a root.
    const denied = host2([probe, "--warm"], { FIN_PLUGIN_ROOT_PKG: pkg });
    expect(await denied.run(commandJob("open", { handle: "data", path: "x", mode: "read" }))).toMatchObject({ t: "error", error: { code: "PLUGIN_PERMISSION_DENIED", details: { perm: "fs", handle: "data" } } });
    expect(await denied.run(commandJob("open", { handle: "tmp", path: "x", mode: "write" }))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "handleUnknown", handle: "tmp" } } });
    expect(await denied.run(commandJob("open", { handle: "pkg", path: "../x", mode: "read" }))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "path", why: "dot", handle: "pkg" } } });
  });

  test("a start with a file not named by a handle is a protocol error: exit 65", async () => {
    const h = host(probe, "--warm");
    await h.next();
    h.send({ t: "start", limits: { aliveMs: 5000 }, job: commandJob("echo"), files: [{ name: "in/x", path: "/abs/x", mode: "read" }] });
    expect(await h.exited).toBe(65);
  });

  test("CRLF host lines are read", async () => {
    const h = host(probe);
    await h.next();
    const job = commandJob("echo", { crlf: true });
    h.sendRaw(`${JSON.stringify({ v: 1, t: "start", seq: 1, limits: { aliveMs: 5000 }, job })}\r\n`);
    expect(await h.outcome(job.id)).toMatchObject({ t: "result", value: { value: { args: { crlf: true } } } });
  });

  test("a known host message of the wrong shape is a protocol error: exit 65", async () => {
    const h = host(probe, "--warm");
    await h.next();
    h.send({ t: "start" });
    expect(await h.exited).toBe(65);
    expect(h.stderr.join("\n")).toMatch(/start/);
  });

  test("a host line over 1 MiB is a protocol error: exit 65", async () => {
    const h = host(probe, "--warm");
    await h.next();
    h.sendRaw("x".repeat(MAX_LINE_BYTES + 16));
    expect(await h.exited).toBe(65);
    expect(h.stderr.join("\n")).toMatch(/1048576/);
  });

  test("a closed stdout (EPIPE) ends the process with 70, not an uncaught exception", async () => {
    const h = host(probe, "--warm");
    await h.next();
    h.child.stdout.destroy();
    h.start(commandJob("echo"));
    expect(await h.exited).toBe(70);
    expect(h.stderr.join("\n")).not.toMatch(/Uncaught|EPIPE/);
  });

  test("a host line with a wrong seq is a protocol error: exit 65", async () => {
    const h = host(probe, "--warm");
    await h.next();
    h.send({ v: 1, t: "shutdown", seq: 9 }, true);
    expect(await h.exited).toBe(65);
    expect(h.stderr.join("\n")).toContain("seq");
  });

  test("shutdown ends the process with 0, stdin EOF (host gone) with 70", async () => {
    const a = host(probe, "--warm");
    await a.next();
    a.send({ t: "shutdown" });
    expect(await a.exited).toBe(0);
    const b = host(probe, "--warm");
    await b.next();
    b.child.stdin.end();
    expect(await b.exited).toBe(70);
  });
});

describe("cancel", () => {
  test("cancel aborts the signal and the job ends cancelled; warm, it stays", async () => {
    const h = host(probe, "--warm");
    const job = commandJob("wait-cancel");
    h.start(job);
    await h.next();
    h.send({ t: "cancel", job: job.id, reason: "user" });
    expect(await h.outcome(job.id)).toMatchObject({ t: "error", error: { code: "JOB_CANCELLED" } });
    await h.next((m) => m.t === "ready");
    expect((await h.run(commandJob("echo"))).t).toBe("result");
  });

  test("cancel fails the job's pending calls", async () => {
    const h = host(probe, "--warm");
    h.calls["project.view"] = () => undefined;
    const job = commandJob("wait-call");
    h.start(job);
    await h.next((m) => m.t === "call");
    h.send({ t: "cancel", job: job.id, reason: "user" });
    expect(await h.outcome(job.id)).toMatchObject({ t: "error", error: { code: "JOB_CANCELLED" } });
  });

  test("a handler that ignores its signal is abandoned with its process", async () => {
    const h = host(probe, "--warm");
    const job = commandJob("ignore-cancel");
    h.start(job);
    await h.next();
    const at = Date.now();
    h.send({ t: "cancel", job: job.id, reason: "user" });
    expect(await h.outcome(job.id)).toMatchObject({ t: "error", error: { code: "JOB_CANCELLED" } });
    expect(Date.now() - at).toBeGreaterThanOrEqual(CANCEL_GRACE_MS - 100);
    expect(await h.exited).toBe(0);
    expect(h.got.some((m) => m.t === "ready")).toBe(false);
  });
});

describe("host calls", () => {
  const project = { id: "p1", name: "Paged", rate: "30", schemaVersion: 1, assets: {}, timelines: [], note: "é".repeat(4000) };

  /** `project`'s JSON in `pages` pages of `rev` (one page's rev can be overridden). */
  function pagesOf(pages: number, rev: number, badPage?: number, bad: "rev" | "page" | "pages" = "rev"): (p: { page?: number }) => unknown {
    const bytes = Buffer.from(JSON.stringify(project));
    const size = Math.ceil(bytes.length / Math.max(pages, 1));
    return ({ page = 0 }) => {
      const odd = page === badPage;
      return {
        bytesB64: bytes.subarray(page * size, (page + 1) * size).toString("base64"),
        page: odd && bad === "page" ? page + 1 : page,
        pages: odd && bad === "pages" ? pages + 1 : pages,
        rev: odd && bad === "rev" ? rev + 1 : rev,
      };
    };
  }

  test("snapshot joins its pages at the job's rev", async () => {
    const h = host(probe);
    h.calls["project.snapshot"] = pagesOf(3, 7);
    const out = await h.run(commandJob("snapshot", {}, 7));
    expect(out).toMatchObject({ t: "result", value: { kind: "data", value: project } });
    expect(h.callsOf("project.snapshot").map((c) => c.params)).toEqual([{}, { page: 1 }, { page: 2 }]);
  });

  test("a snapshot page of another rev is PLUGIN_PROTOCOL", async () => {
    const h = host(probe);
    h.calls["project.snapshot"] = pagesOf(3, 7, 2);
    const out = await h.run(commandJob("snapshot", {}, 7));
    expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "snapshotRev", expected: 7, got: 8 } } });
  });

  test("an out-of-order page, a changed page count or no pages is PLUGIN_PROTOCOL", async () => {
    const cases: Array<[ReturnType<typeof pagesOf>, Record<string, unknown>]> = [
      [pagesOf(3, 7, 1, "page"), { reason: "snapshotPage", page: 1, expected: 1, got: 2 }],
      [pagesOf(3, 7, 2, "pages"), { reason: "snapshotPages", page: 2, expected: 3, got: 4 }],
      [pagesOf(0, 7), { reason: "snapshotPages", page: 0, got: 0 }],
    ];
    const h = host(probe, "--warm");
    for (const [pages, details] of cases) {
      h.calls["project.snapshot"] = pages;
      expect(await h.run(commandJob("snapshot", {}, 7))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details } });
    }
  });

  test("fetch reads the body in pages until eof", async () => {
    const h = host(probe);
    const body = Buffer.from("<title>Hi</title>".padEnd(2500, "."));
    h.calls["net.fetch"] = () => ({ status: 200, headers: [{ name: "content-type", value: "text/html" }], handle: "b1", length: body.length });
    h.calls["net.read"] = ({ offset, length }: { offset: number; length: number }) => ({ bytesB64: body.subarray(offset, offset + length).toString("base64"), eof: offset + length >= body.length });
    const job = commandJob("fetch", { url: "https://api.example.org/x" }, 7, context({ pageBytes: 1000 }));
    const out = await h.run(job);
    expect(out).toMatchObject({ t: "result", value: { kind: "data", value: { status: 200, redirect: false, text: body.toString() } } });
    expect(h.callsOf("net.fetch")[0]?.params).toEqual({ request: { method: "GET", url: "https://api.example.org/x" } });
    expect(h.callsOf("net.read").map((c) => c.params)).toEqual([0, 1000, 2000].map((offset) => ({ handle: "b1", offset, length: offset === 2000 ? 500 : 1000 })));
  });

  test("a body shorter than its length is PLUGIN_PROTOCOL", async () => {
    const h = host(probe);
    h.calls["net.fetch"] = () => ({ status: 200, headers: [], handle: "b1", length: 10 });
    h.calls["net.read"] = () => ({ bytesB64: Buffer.from("abc").toString("base64"), eof: true });
    const out = await h.run(commandJob("fetch", { url: "https://api.example.org/x", grant: "g" }));
    expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "bodyLength", length: 10, got: 3 } } });
    expect(h.callsOf("net.fetch")[0]?.params).toMatchObject({ grant: "g" });
  });

  test("a zero-length body is one empty eof page", async () => {
    const h = host(probe);
    h.calls["net.fetch"] = () => ({ status: 204, headers: [], handle: "b0", length: 0 });
    h.calls["net.read"] = () => ({ bytesB64: "", eof: true });
    expect(await h.run(commandJob("fetch", { url: "https://api.example.org/x" }))).toMatchObject({ t: "result", value: { value: { status: 204, text: "" } } });
    expect(h.callsOf("net.read").map((c) => c.params)).toEqual([{ handle: "b0", offset: 0, length: 1 }]);
  });

  test("an over-long page, an empty page before eof and a body over 64 MiB are PLUGIN_PROTOCOL", async () => {
    const h = host(probe, "--warm");
    const url = "https://api.example.org/x";
    h.calls["net.fetch"] = () => ({ status: 200, headers: [], handle: "b1", length: 3000 });
    h.calls["net.read"] = ({ length }: { length: number }) => ({ bytesB64: Buffer.alloc(length + 1).toString("base64"), eof: false });
    expect(await h.run(commandJob("fetch", { url }, 7, context({ pageBytes: 1000 })))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "bodyPage", offset: 0, length: 1000, got: 1001 } } });
    h.calls["net.read"] = () => ({ bytesB64: "", eof: false });
    expect(await h.run(commandJob("fetch", { url }))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "bodyPage", offset: 0 } } });
    const reads = h.callsOf("net.read").length;
    h.calls["net.fetch"] = () => ({ status: 200, headers: [], handle: "b2", length: (64 << 20) + 1 });
    expect(await h.run(commandJob("fetch", { url }))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "bodyTooLarge", length: (64 << 20) + 1, max: 64 << 20 } } });
    expect(h.callsOf("net.read")).toHaveLength(reads);
  });

  test("a call too large for one line fails the call, not the process", async () => {
    const h = host(probe, "--warm");
    expect(await h.run(commandJob("view-huge"))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "tooLarge", method: "project.view" } } });
    expect(h.callsOf("project.view")).toEqual([]);
    expect((await h.run(commandJob("echo"))).t).toBe("result");
  });

  test("a call's error reply reaches the handler as a PluginError", async () => {
    const h = host(probe);
    h.calls["project.view"] = () => ({ error: { code: "PLUGIN_PERMISSION_DENIED", message: "no", details: { perm: "project:read" } } });
    const out = await h.run(commandJob("view", { budget: 100 }));
    expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PERMISSION_DENIED", details: { perm: "project:read" } } });
    expect(h.callsOf("project.view")[0]?.params).toEqual({ budget: 100 });
  });

  test("log is a call whose reply nobody waits for", async () => {
    const h = host(probe);
    h.calls["log"] = () => undefined;
    const out = await h.run(commandJob("log", { msg: "hello" }));
    expect(out).toMatchObject({ t: "result", value: { kind: "data", value: null } });
    expect(h.callsOf("log")[0]?.params).toEqual({ level: "warn", msg: "hello" });
  });
});

describe("errors", () => {
  const cases: Array<[string, Record<string, unknown>]> = [
    ["fail-plugin", { code: "PROBE_FAILED", message: "the probe failed", details: { at: 1, fix: "try again" } }],
    ["fail-like", { code: "PROBE_LIKE", message: "like a plugin error", details: { b: 2 } }],
    ["fail-generic", { code: "PLUGIN_COMMAND_FAILED", message: "boom", details: { name: "TypeError" } }],
    ["fail-enoent", { code: "PLUGIN_COMMAND_FAILED", details: { name: "Error", nodeCode: "ENOENT" } }],
    ["no-such-command", { code: "PLUGIN_PROTOCOL", details: { reason: "unknownCommand", command: "no-such-command" } }],
    ["bad-result", { code: "PLUGIN_PROTOCOL", details: { reason: "badResult" } }],
    ["bigint", { code: "PLUGIN_PROTOCOL", details: { reason: "badResult" } }],
    ["cycle", { code: "PLUGIN_PROTOCOL", details: { reason: "badResult" } }],
    ["big", { code: "PLUGIN_PROTOCOL", details: { reason: "tooLarge", bytes: expect.any(Number) } }],
    // An error line over 1 MiB is retried with its message cut to 1 KiB and no details…
    ["big-error", { code: "PLUGIN_COMMAND_FAILED", message: "x".repeat(1024) }],
    ["bigint-details", { code: "PROBE_ODD", message: "odd details" }],
    // …and when even that does not fit, it is a fixed tooLarge.
    ["big-code", { code: "PLUGIN_PROTOCOL", details: { reason: "tooLarge", bytes: expect.any(Number) } }],
  ];

  test("a handler's failure becomes the job's error, and a warm process keeps serving", async () => {
    const h = host(probe, "--warm");
    for (const [command, error] of cases) {
      const out = await h.run(commandJob(command));
      expect([command, out]).toMatchObject([command, { t: "error", error }]);
      if (command === "big-error" || command === "bigint-details") expect([command, out]).not.toHaveProperty("1.error.details");
      await h.next((m) => m.t === "ready", h.got.indexOf(out));
    }
    const kind = { ...commandJob("echo"), kind: "plugin.hook" };
    expect(await h.run(kind)).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "kind", kind: "plugin.hook", version: 1 } } });
    expect(await h.run({ ...commandJob("echo"), params: { command: 1 } } as never)).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "params" } } });
    expect(await h.run(commandJob("echo", {}, 7, null))).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "context" } } });
    expect((await h.run(commandJob("echo"))).t).toBe("result");
    expect(h.problems).toEqual([]);
  });

  test("node_permission_denials_surface_as_errors", async () => {
    const outside = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-outside-")));
    try {
      writeFileSync(join(outside, "secret.txt"), "no");
      const h = confined(probe, pkg, true);
      const out = await h.run(commandJob("read-outside", { path: join(outside, "secret.txt") }));
      expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PERMISSION_DENIED", details: { perm: "fs", nodePermission: "FileSystemRead" } } });
      expect(JSON.stringify(out)).not.toContain(outside);
      await h.next((m) => m.t === "ready");
      expect((await h.run(commandJob("echo"))).t).toBe("result");
      expect(h.child.exitCode).toBeNull();
    } finally {
      rmSync(outside, { recursive: true, force: true });
    }
  });
});

describe("the ts-tools example", () => {
  const dir = join(import.meta.dirname, "..", "..", "..", "examples", "plugins", "ts-tools");

  test("bundled example has no import outside node: and itself", () => {
    const text = readFileSync(example, "utf8");
    const specs = [...text.matchAll(/(?:^|[\s;])(?:import|export)\b[^;"'`]*?\bfrom\s*["']([^"']+)["']|\bimport\s*\(\s*["']([^"']+)["']|^\s*import\s*["']([^"']+)["']/gm)].map((m) => m[1] ?? m[2] ?? m[3]);
    expect(specs.length).toBeGreaterThan(0);
    expect(specs.filter((s) => !s?.startsWith("node:"))).toEqual([]);
    expect(text).not.toMatch(/\brequire\s*\(/);
    expect(text).not.toMatch(/^\s*import\s*\{|^\s*export\s/m);
  });

  test("its manifest passes 8A validate", async () => {
    const { validateManifest } = await import("@finisher/fin-node");
    const report = JSON.parse(await validateManifest(dir, "dev")) as { ok: boolean; errors?: unknown[]; manifest?: { contributes?: { commands?: Array<{ name: string; writes?: boolean }> } } };
    expect(report.errors ?? []).toEqual([]);
    expect(report.ok).toBe(true);
    expect(report.manifest?.contributes?.commands?.map((c) => [c.name, c.writes])).toEqual([["trim-silence", true], ["fetch-title", false]]);
  });

  test("trim-silence and fetch-title run under the node runtime's permission flags", async () => {
    const h = confined(example, dir, true);
    const project = {
      id: "p1",
      name: "Talk",
      rate: "30",
      schemaVersion: 1,
      assets: {},
      timelines: [
        {
          id: "tl1",
          name: "Main",
          rate: "30",
          resolution: { width: 1920, height: 1080 },
          tracks: [
            { id: "v1", kind: "video", name: "V", items: [{ id: "it1", start: "0", duration: "1", audio: { gain: -90 } }] },
            { id: "a1", kind: "audio", name: "A", items: [{ id: "it2", start: "0", duration: "1", audio: { gain: -70 } }, { id: "it3", start: "1", duration: "1", audio: { gain: -6 } }, { id: "it4", start: "2", duration: "1" }] },
            { id: "a2", kind: "audio", name: "B", mute: true, items: [{ id: "it5", start: "0", duration: "1" }] },
          ],
        },
      ],
    };
    h.calls["project.snapshot"] = () => ({ bytesB64: Buffer.from(JSON.stringify(project)).toString("base64"), page: 0, pages: 1, rev: 7 });
    h.calls["log"] = () => ({});
    expect(await h.run(commandJob("trim-silence", { thresholdDb: -60 }))).toMatchObject({
      t: "result",
      value: { kind: "tx", ops: [{ op: "item.delete", item: "it2", mode: "ripple" }, { op: "item.delete", item: "it5", mode: "ripple" }] },
    });
    const page = Buffer.from("<html><head><title>\n  Example   Domain </title></head></html>");
    h.calls["net.fetch"] = () => ({ status: 200, headers: [], handle: "h1", length: page.length });
    h.calls["net.read"] = () => ({ bytesB64: page.toString("base64"), eof: true });
    expect(await h.run(commandJob("fetch-title", { url: "https://api.example.org/" }))).toMatchObject({ t: "result", value: { kind: "data", value: { status: 200, title: "Example Domain" } } });
    expect(h.callsOf("net.fetch")[0]?.params).toEqual({ request: { method: "GET", url: "https://api.example.org/", headers: [{ name: "accept", value: "text/html" }] } });
    expect(h.problems).toEqual([]);
  });
});

describe("hook handlers (7F Task 9)", () => {
  const request = (event: string, payload: unknown) => ({
    event,
    v: 1,
    session: { id: "s1", role: "editor", mode: "plan", harness: "builtin" },
    project: { id: "p1" },
    payload,
  });

  test("hello_announces_hook_kind_only_with_hooks", async () => {
    const plain = host(probe, "--warm");
    expect((await plain.next()) as unknown).toMatchObject({ t: "hello", kinds: [{ kind: "plugin.command", version: 1 }] });
    const h = host(hooked, "--warm");
    expect((await h.next()) as unknown).toMatchObject({
      t: "hello",
      kinds: [
        { kind: "plugin.command", version: 1 },
        { kind: "plugin.hook", version: 1 },
      ],
    });
    // A plugin without hooks refuses a hook job as a wrong kind.
    const out = await plain.run(hookJob("guard", request("PreCommand", {})));
    expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "kind", kind: "plugin.hook" } } });
    // Its commands still run.
    expect(await h.run(commandJob("seen"))).toMatchObject({ t: "result", value: { kind: "data", value: [] } });
  });

  test("hook_handler_round_trip", async () => {
    const cold = host(hooked);
    const job = hookJob("guard", request("PreCommand", { command: "history.delete" }));
    expect(await cold.run(job)).toMatchObject({ t: "result", job: job.id, value: { reply: "block", reason: "no deletes in p1" } });
    expect(await cold.exited).toBe(0);
    const h = host(hooked, "--warm");
    expect(await h.run(hookJob("guard", request("PreCommand", { command: "history.list" })))).toMatchObject({ t: "result", value: { reply: "allow" } });
    // No answer is allow; a host call works inside a hook.
    expect(await h.run(hookJob("quiet", request("JobDone", {})))).toMatchObject({ t: "result", value: { reply: "allow" } });
    h.calls["project.view"] = () => ({ text: "timeline: 2 items" });
    expect(await h.run(hookJob("view", request("PreCommand", {})))).toMatchObject({ t: "result", value: { reply: "context", text: "timeline: 2 items" } });
    // A server-scoped request (no session, no project) reaches the handler.
    const bare = { event: "JobDone", v: 1, payload: { jobId: "j9" } };
    expect(await h.run(hookJob("audit", bare))).toMatchObject({ t: "result", value: { reply: "context", text: "JobDone v1 by @test/probe" } });
    // Params that are no hook run are a protocol error.
    const bad = { ...hookJob("guard", request("PreCommand", {})), params: { handler: 1 } };
    expect(await h.run(bad as never)).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "params" } } });
    expect(h.problems).toEqual([]);
  });

  test("two_handlers_on_one_event_dispatch_by_name", async () => {
    const h = host(hooked, "--warm");
    const req = request("PreCommand", { command: "history.delete" });
    expect(await h.run(hookJob("audit", req))).toMatchObject({ t: "result", value: { reply: "context", text: "PreCommand v1 by @test/probe" } });
    expect(await h.run(hookJob("guard", req))).toMatchObject({ t: "result", value: { reply: "block", reason: "no deletes in p1" } });
    expect(await h.run(hookJob("greet", request("SessionStart", {})))).toMatchObject({ t: "result", value: { reply: "context", text: "hello s1" } });
    expect(await h.run(commandJob("seen"))).toMatchObject({ t: "result", value: { kind: "data", value: ["audit", "guard", "greet"] } });
  });

  test("unknown_handler_is_plugin_error", async () => {
    const h = host(hooked, "--warm");
    for (const name of ["nobody", "constructor", "__proto__"]) {
      const out = await h.run(hookJob(name, request("PreCommand", {})));
      expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "unknownHook", handler: name } } });
    }
  });

  test("a_handler_reads_no_project_dir: the exported HookRequest is the plugin's, the project without its folder (#439)", () => {
    const def: PluginDefinition = {
      hooks: {
        // @ts-expect-error a plugin's request names the project by id only: no host path
        typed: (req: HookRequest) => ({ reply: "context", text: `${req.project?.id} in ${req.project?.dir}` }),
      },
    };
    expect(Object.keys(def.hooks ?? {})).toEqual(["typed"]);
  });

  test("an_old_hosts_dir_never_reaches_the_handler: the project is projected to its id at run time (#439)", async () => {
    const h = host(hooked, "--warm");
    const legacy = { ...request("PreCommand", {}), project: { id: "p1", dir: "/synthetic/project" } };
    expect(await h.run(hookJob("project", legacy))).toMatchObject({ t: "result", value: { reply: "context", text: '{"id":"p1"}' } });
  });

  test("modify_reply_cannot_be_returned", async () => {
    // The types: a hook answers allow, block or context, never modify (spec §9.1).
    const def: PluginDefinition = {
      hooks: {
        // @ts-expect-error a `modify` reply is not a HookReply
        typed: () => ({ reply: "modify", payload: {} }),
      },
    };
    expect(Object.keys(def.hooks ?? {})).toEqual(["typed"]);
    // At run time, an untyped one is refused, as is a known reply with an unknown field.
    expect(() => toHookOut({ reply: "modify", payload: {} } as never)).toThrow(/neither allow, block nor context/);
    expect(() => toHookOut({ reply: "block" } as never)).toThrow();
    expect(() => toHookOut({ reply: "context", text: 1 } as never)).toThrow();
    expect(() => toHookOut({ reply: "allow", extra: 1 } as never)).toThrow();
    expect(toHookOut(undefined)).toEqual({ reply: "allow" });
    // `null` is no reply (only nothing is allow): an untyped handler returning it fails, so a
    // `PreMerge` fails closed (Decision 3) rather than allowing.
    expect(() => toHookOut(null as never)).toThrow(/neither allow, block nor context/);
    expect(toHookOut({ reply: "block", reason: "r" })).toEqual({ reply: "block", reason: "r" });
    const h = host(hooked, "--warm");
    for (const name of ["untyped", "extra", "null"]) {
      const out = await h.run(hookJob(name, request("PreCommand", {})));
      expect(out).toMatchObject({ t: "error", error: { code: "PLUGIN_PROTOCOL", details: { reason: "badReply" } } });
    }
  });
});
