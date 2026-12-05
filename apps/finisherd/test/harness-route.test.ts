// 6F Task 12 (plan Decision 24): `finisherd --preview-harness <dir>` serves `<dir>` at `/harness/`
// with `Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp`
// and `Cross-Origin-Resource-Policy: same-origin` (the page is cross-origin isolated, so
// `SharedArrayBuffer` exists), `Content-Type` from a fixed table, nothing else. Off by default;
// on a remote listener only with `--preview-harness-remote`; no path leaves `<dir>`.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { connect, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { parseArgs } from "../src/config.ts";
import { HARNESS_TYPES, makeHarness } from "../src/http/harness.ts";
import { type ListenerPolicy, loopbackPolicy } from "../src/http/policy.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { makeTicketedWebSocketServer } from "../src/upgrade.ts";
import { AgentServer } from "./support/agent-server.ts";
import { startServer, type RunningServer } from "./support/ndjson-client.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

let tmp: string;
let fileLinks = true;
let warned = false;
let dir: string;
let server: RunningServer | AgentServer | undefined;
const scopes: Scope.Closeable[] = [];

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

const WASM = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-harness-")));
  dir = join(tmp, "harness");
  mkdirSync(join(dir, "wasm"), { recursive: true });
  writeFileSync(join(dir, "index.html"), "<!doctype html><title>harness</title>");
  writeFileSync(join(dir, "harness.js"), "export const x = 1;\n");
  writeFileSync(join(dir, "worker.mjs"), "self.onmessage = () => {};\n");
  writeFileSync(join(dir, "wasm", "fin_wasm_bg.wasm"), WASM);
  writeFileSync(join(dir, "client.json"), '{"enabled":false}');
  for (const f of ["notes.txt", "style.css", "pic.svg", "README", "PAGE.HTML", ".hidden.js"]) writeFileSync(join(dir, f), "not served");
  writeFileSync(join(tmp, "secret.js"), "SECRET outside the harness");
  mkdirSync(join(tmp, "outside"));
  writeFileSync(join(tmp, "outside", "x.js"), "SECRET outside the harness");
  symlinkSync(join(tmp, "outside"), join(dir, "linked"), DIR_LINK);
  fileLinks = true;
  try {
    symlinkSync(join(tmp, "secret.js"), join(dir, "escape.js"));
    symlinkSync(join(dir, "harness.js"), join(dir, "alias.js"));
  } catch (e) {
    // A file symlink on Windows needs SeCreateSymbolicLinkPrivilege (elevation or Developer Mode);
    // a non-elevated run leaves out the checks that need one.
    if (process.platform !== "win32" || (e as NodeJS.ErrnoException).code !== "EPERM") throw e;
    fileLinks = false;
    if (!warned) console.warn("harness-route.test: cannot create file symlinks here (non-elevated Windows); skipping the file-link checks");
    warned = true;
  }
});

afterEach(async () => {
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  await server?.stop();
  server = undefined;
  vi.unstubAllEnvs();
  rmSync(tmp, { recursive: true, force: true });
});

interface Got {
  status: number;
  headers: Record<string, string | string[] | undefined>;
  body: Buffer;
}

const call = (port: number, path: string, headers: Record<string, string> = {}, method = "GET") =>
  new Promise<Got>((done, reject) => {
    const req = request({ host: "127.0.0.1", port, method, path, headers: { host: `127.0.0.1:${port}`, ...headers }, agent: false }, (res) => {
      const chunks: Buffer[] = [];
      res.on("data", (c: Buffer) => chunks.push(c));
      res.on("end", () => done({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks) }));
      res.on("error", reject);
    });
    req.on("error", reject);
    req.end();
  });

const remotePolicy = (port: () => number): ListenerPolicy => ({ name: "remote", hosts: () => [`127.0.0.1:${port()}`], origins: () => [], maxUnauthenticated: 16 });

/** A listener whose raw routes are the media wiring's (as `main.ts` builds it), with `harness`. */
type Get = ((path: string, headers?: Record<string, string>, method?: string) => Promise<Got>) & { readonly port: number };

async function listen(
  harness: { dir: string; remote?: boolean } | undefined,
  kind: "loopback" | "remote" = "loopback",
  logs: string[] = [],
  pool: { headersTimeoutMs?: number; maxUnauthenticated?: number } = {},
): Promise<Get> {
  const scope = Effect.runSync(Scope.make());
  scopes.push(scope);
  const wiring = mediaWiring({ cache: undefined } as never, { onDrop: () => {} } as never, (m) => logs.push(m), undefined, undefined, harness);
  let port = 0;
  const policy = kind === "loopback" ? loopbackPolicy(() => port, () => []) : remotePolicy(() => port);
  const built = await Effect.runPromise(
    Scope.provide(makeTicketedWebSocketServer({ check: () => ({ ok: false, status: 401, reason: "badTicket" }), maxPayload: 1024, policy, media: wiring.http(policy), ...pool }), scope),
  );
  port = built.port;
  return Object.assign((path: string, headers?: Record<string, string>, method?: string) => call(port, path, headers, method), { port });
}

/** A raw keep-alive socket: `send` writes one GET and answers the bytes of its whole response. */
async function keepAlive(port: number): Promise<{ socket: Socket; send: (path: string, length: number) => Promise<string>; closed: () => boolean }> {
  const socket = connect(port, "127.0.0.1");
  await new Promise<void>((done, reject) => socket.once("connect", done).once("error", reject));
  let closed = false;
  let got = "";
  let want: ((s: string) => void) | undefined;
  let need = 0;
  socket.on("close", () => (closed = true));
  socket.on("error", () => undefined);
  socket.on("data", (c: Buffer) => {
    got += c.toString("latin1");
    const end = got.indexOf("\r\n\r\n");
    if (want !== undefined && end >= 0 && got.length >= end + 4 + need) {
      const all = got;
      got = "";
      want(all);
      want = undefined;
    }
  });
  const send = (path: string, length: number) =>
    new Promise<string>((done, reject) => {
      if (closed) return reject(new Error("socket closed"));
      need = length;
      want = done;
      socket.once("close", () => reject(new Error("socket closed")));
      socket.write(`GET ${path} HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\n\r\n`);
    });
  return { socket, send, closed: () => closed };
}

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** A listener serving the harness alone, with its stream limits. */
async function listenHarness(limits: { maxStreams?: number; stallMs?: number }): Promise<Get> {
  const scope = Effect.runSync(Scope.make());
  scopes.push(scope);
  let port = 0;
  const policy = loopbackPolicy(() => port, () => []);
  const harness = makeHarness({ dir }, policy, () => undefined, limits)!;
  const built = await Effect.runPromise(
    Scope.provide(makeTicketedWebSocketServer({ check: () => ({ ok: false, status: 401, reason: "badTicket" }), maxPayload: 1024, policy, media: harness }), scope),
  );
  port = built.port;
  return Object.assign((path: string, headers?: Record<string, string>, method?: string) => call(port, path, headers, method), { port });
}

/** A client that asks for `path` and then reads nothing; `drain` reads what was sent and waits for the close. */
async function stalled(port: number, path: string): Promise<{ socket: Socket; drain: () => Promise<number> }> {
  const socket = connect(port, "127.0.0.1");
  await new Promise<void>((done, reject) => socket.once("connect", done).once("error", reject));
  socket.on("error", () => undefined);
  let got = 0;
  const closed = new Promise<void>((done) => socket.once("close", () => done()));
  socket.write(`GET ${path} HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\n\r\n`);
  socket.pause();
  const drain = async () => {
    socket.on("data", (c: Buffer) => (got += c.length));
    socket.resume();
    await closed;
    return got;
  };
  return { socket, drain };
}

describe("the preview harness route", () => {
  // Load-sensitive: this test and the next start a real finisherd, about 1 s idle but minutes at load
  // average 200, so they get the 120 s budget the other server-starting tests use (media-cache.test.ts).
  test("harness_off_by_default: no flag, no route", { timeout: 120_000 }, async () => {
    expect(parseArgs(["--server-data", "/sd"])).toEqual({ serverData: resolve("/sd") });
    const get = await listen(undefined);
    for (const path of ["/harness/", "/harness/index.html", "/harness/harness.js", "/harness"]) {
      const got = await get(path);
      expect(got.status, path).toBe(404);
      expect(got.headers["cross-origin-embedder-policy"], path).toBeUndefined();
    }
    // The real server, started without the flag: in this process (the flag's own test spawns it,
    // for the command line), spawned on Windows, where a server takes native state the process
    // keeps after its stop (the ACL broker's handles, the token's and threads' DACLs).
    const sd = join(tmp, "sd");
    mkdirSync(sd, { mode: 0o700 });
    if (process.platform === "win32") server = await startServer(sd);
    else {
      const s = new AgentServer(sd);
      s.quietStdout = true;
      server = s;
      await s.start();
    }
    expect((await call(server.info.wsPort, "/harness/index.html")).status).toBe(404);
  });

  test("harness_headers_coop_coep_corp: the page and its modules are cross-origin isolated", { timeout: 120_000 }, async () => {
    expect(parseArgs(["--preview-harness", dir])).toMatchObject({ previewHarness: { dir } });
    expect(parseArgs([`--preview-harness=${dir}`, "--preview-harness-remote"])).toMatchObject({ previewHarness: { dir, remote: true } });
    const get = await listen({ dir });
    for (const [path, body] of [
      ["/harness/", "<!doctype html><title>harness</title>"],
      ["/harness/index.html", "<!doctype html><title>harness</title>"],
      ["/harness/harness.js", "export const x = 1;\n"],
      ["/harness/wasm/fin_wasm_bg.wasm", WASM.toString("latin1")],
    ] as const) {
      const got = await get(path);
      expect(got.status, path).toBe(200);
      expect(got.body.toString("latin1"), path).toBe(body);
      expect(got.headers["cross-origin-opener-policy"], path).toBe("same-origin");
      expect(got.headers["cross-origin-embedder-policy"], path).toBe("require-corp");
      expect(got.headers["cross-origin-resource-policy"], path).toBe("same-origin");
      expect(got.headers["x-content-type-options"], path).toBe("nosniff");
      expect(got.headers["cache-control"], path).toBe("no-store");
      expect(got.headers["access-control-allow-origin"], path).toBeUndefined();
      const head = await get(path, {}, "HEAD");
      expect(head.status, path).toBe(200);
      expect(head.body.length, path).toBe(0);
      expect(head.headers["content-length"], path).toBe(String(Buffer.byteLength(body, "latin1")));
    }
    // A link inside the folder to a file inside it is that file.
    if (fileLinks) expect((await get("/harness/alias.js")).body.toString()).toBe("export const x = 1;\n");
    // Only reads, and only for the listener's own Host and Origin (DNS rebinding).
    expect((await get("/harness/index.html", {}, "POST")).status).toBe(405);
    expect((await get("/harness/index.html", { host: "evil.example.test" })).status).toBe(403);
    expect((await get("/harness/index.html", { origin: "https://evil.example.test" })).status).toBe(403);
    // The real server, with the flag: `main` passes it through.
    const sd = join(tmp, "sd");
    mkdirSync(sd, { mode: 0o700 });
    server = await startServer(sd, 15_000, process.env, ["--preview-harness", dir]);
    const real = await call(server.info.wsPort, "/harness/index.html");
    expect(real.status).toBe(200);
    expect(real.headers["cross-origin-embedder-policy"]).toBe("require-corp");
    expect(real.headers["cross-origin-opener-policy"]).toBe("same-origin");
  });

  test("harness_socket_leaves_the_pool: a served harness socket outlives the header timeout and frees its slot", async () => {
    const JS = "export const x = 1;\n";
    const get = await listen({ dir }, "loopback", [], { headersTimeoutMs: 300, maxUnauthenticated: 1 });
    const c = await keepAlive(get.port);
    try {
      expect(await c.send("/harness/harness.js", JS.length)).toMatch(/^HTTP\/1\.1 200[\s\S]*export const x = 1;\n$/);
      // The pool's one slot is free again: another client is served at once.
      expect((await get("/harness/index.html")).status).toBe(200);
      // Past the header timeout the same socket still serves (a reused keep-alive socket).
      await pause(700);
      expect(c.closed()).toBe(false);
      expect(await c.send("/harness/harness.js", JS.length)).toMatch(/^HTTP\/1\.1 200[\s\S]*export const x = 1;\n$/);
    } finally {
      c.socket.destroy();
    }
  });

  test("harness_streams_capped_and_stalls_cut: a full listener is 503, a reader that stops is cut off", async () => {
    // Larger than any socket buffer: the server must wait on the reader.
    writeFileSync(join(dir, "big.js"), Buffer.alloc(48 * 1024 * 1024, 0x20));
    const get = await listenHarness({ maxStreams: 1, stallMs: 300 });
    const slow = await stalled(get.port, "/harness/big.js");
    await pause(100);
    // The one stream is taken: try again later.
    const busy = await get("/harness/index.html");
    expect(busy.status).toBe(503);
    expect(busy.headers["retry-after"]).toBeDefined();
    expect(busy.headers["cache-control"]).toBe("no-store");
    // The reader that stopped is cut off after the stall time (it got part of the file, and then
    // the close), and its slot is free again.
    await pause(1000);
    expect((await get("/harness/index.html")).status).toBe(200);
    expect(await slow.drain()).toBeLessThan(48 * 1024 * 1024);
    // A reader that reads gets every byte, streamed.
    const whole = await get("/harness/big.js");
    expect(whole.status).toBe(200);
    expect(whole.body.length).toBe(48 * 1024 * 1024);
  });

  test("harness_refuses_remote_listener_without_flag", async () => {
    expect(() => parseArgs(["--preview-harness-remote"])).toThrow(/--preview-harness-remote needs --preview-harness/);
    expect(() => parseArgs(["--preview-harness", join(tmp, "missing")])).toThrow(/--preview-harness/);
    expect(() => parseArgs(["--preview-harness", join(dir, "index.html")])).toThrow(/--preview-harness/);
    const logs: string[] = [];
    const refused = await listen({ dir }, "remote", logs);
    expect((await refused("/harness/index.html")).status).toBe(404);
    expect(logs.join("\n")).toMatch(/preview harness.*remote listener.*--preview-harness-remote/);
    // The loopback listener of the same server still serves it.
    expect((await (await listen({ dir }))("/harness/index.html")).status).toBe(200);
    const allowed = await listen({ dir, remote: true }, "remote");
    const got = await allowed("/harness/index.html");
    expect(got.status).toBe(200);
    expect(got.headers["cross-origin-embedder-policy"]).toBe("require-corp");
  });

  test("harness_no_path_escape: dot segments, their encodings and links out of the folder are 404", async () => {
    const get = await listen({ dir });
    for (const path of [
      "/harness/../secret.js",
      "/harness/%2e%2e/secret.js",
      "/harness/%2E%2E/secret.js",
      "/harness/..%2fsecret.js",
      "/harness/%2e%2e%2fsecret.js",
      "/harness/..%5csecret.js",
      "/harness/wasm/../../secret.js",
      "/harness/wasm/%2e%2e/%2e%2e/secret.js",
      "/harness/./harness.js",
      "/harness/%2e/harness.js",
      "/harness//harness.js",
      "/harness/harness.js/",
      "/harness/harness.js%00",
      "/harness/harness.js%00.js",
      "/harness/%2fetc%2fpasswd.js",
      `/harness/${encodeURIComponent(join(tmp, "secret.js"))}`,
      ...(fileLinks ? ["/harness/escape.js"] : []),
      "/harness/linked/x.js",
      "/harness/%E0%A4%A.js",
      "/harness/wasm",
      "/harness/wasm/",
      "/harness/missing.js",
      "/harnessx/index.html",
      "/harness/C:%5csecret.js",
    ]) {
      const got = await get(path);
      expect(got.status, path).toBe(404);
      expect(got.body.toString(), path).not.toContain("SECRET");
    }
    // The query is no part of the path.
    expect((await get("/harness/harness.js?v=1")).status).toBe(200);
  });

  test("harness_content_types_fixed: .html .js .mjs .wasm .json, nothing else", async () => {
    expect(HARNESS_TYPES).toEqual({
      ".html": "text/html; charset=utf-8",
      ".js": "text/javascript; charset=utf-8",
      ".mjs": "text/javascript; charset=utf-8",
      ".wasm": "application/wasm",
      ".json": "application/json",
    });
    const get = await listen({ dir });
    for (const [path, type] of [
      ["/harness/index.html", "text/html; charset=utf-8"],
      ["/harness/harness.js", "text/javascript; charset=utf-8"],
      ["/harness/worker.mjs", "text/javascript; charset=utf-8"],
      ["/harness/wasm/fin_wasm_bg.wasm", "application/wasm"],
      ["/harness/client.json", "application/json"],
    ] as const) {
      const got = await get(path);
      expect(got.status, path).toBe(200);
      expect(got.headers["content-type"], path).toBe(type);
    }
    for (const path of ["/harness/notes.txt", "/harness/style.css", "/harness/pic.svg", "/harness/README", "/harness/PAGE.HTML", "/harness/.hidden.js"]) {
      const got = await get(path);
      expect(got.status, path).toBe(404);
      expect(got.body.toString(), path).not.toContain("not served");
    }
  });
});
