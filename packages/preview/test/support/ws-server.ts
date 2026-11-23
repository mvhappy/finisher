// A scripted `/rpc` server for the wire client's tests (#317): `finisherd`'s version check (the
// highest offered `finisher.v<n>` in its range, else 426 with `{protocol: {min, max}}`, both
// `finisherd`'s own `chooseProtocol` and `versionRefusal`, which `upgrade.ts` uses) and its plain
// `GET /rpc` 426 (`http/front.ts`), with the frames after the upgrade scripted by the test. Only
// `protocol-range.ts` is loaded (it imports nothing but the contracts): `upgrade.ts` would load
// the engine's native binary. The refusal's HTTP head is a copy of `upgrade.ts`'s `refuse`.
// `ws` is `finisherd`'s dependency, resolved from there as `scripts/e2e/device-lib.mjs` does.
import { createServer, type IncomingMessage } from "node:http";
import { createRequire } from "node:module";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import type { Duplex } from "node:stream";
import { chooseProtocol, SERVER_PROTOCOL, versionRefusal } from "../../../../apps/finisherd/src/protocol-range.ts";

const ROOT = join(import.meta.dirname, "../../../..");
const ws = createRequire(join(ROOT, "apps/finisherd/package.json"))("ws") as WsModule;

export interface Range {
  readonly min: number;
  readonly max: number;
}

/** What the tests use of `ws`. */
interface WsSocket {
  send(data: string): void;
  close(code?: number): void;
  terminate(): void;
  on(event: "message", f: (data: unknown) => void): void;
  on(event: "close", f: () => void): void;
}
interface WsModule {
  WebSocketServer: new (opts: { noServer: true; handleProtocols: (protocols: Set<string>) => string | false }) => {
    handleUpgrade(req: IncomingMessage, socket: Duplex, head: Buffer, done: (s: WsSocket) => void): void;
    close(): void;
  };
  WebSocket: new (url: string, protocols: string[]) => {
    once(event: "unexpected-response", f: (req: unknown, res: IncomingMessage) => void): void;
    once(event: "open" | "error", f: (e?: unknown) => void): void;
    close(): void;
  };
}
export const WsClient = ws.WebSocket;

export type Frame = Record<string, unknown> & { readonly _tag: string };

/** One accepted WebSocket: what the client offered and sent, and a way to answer. */
export class Conn {
  readonly offered: readonly string[];
  readonly received: Frame[] = [];
  readonly closed: Promise<void>;
  #socket: WsSocket;
  #waiters: Array<() => void> = [];
  constructor(socket: WsSocket, offered: readonly string[], onRequest: (conn: Conn, req: Frame) => void) {
    this.#socket = socket;
    this.offered = offered;
    this.closed = new Promise((resolve) => socket.on("close", () => resolve()));
    socket.on("message", (data) => {
      for (const line of String(data).split("\n").filter((l) => l.length > 0)) {
        const frame = JSON.parse(line) as Frame;
        this.received.push(frame);
        if (frame._tag === "Request") onRequest(this, frame);
      }
      for (const wake of this.#waiters.splice(0)) wake();
    });
  }
  /** The ticket the client offered (`finisher.ticket.<t>`). */
  get ticket(): string | undefined {
    return this.offered.find((p) => p.startsWith("finisher.ticket."))?.slice("finisher.ticket.".length);
  }
  send(frame: Record<string, unknown>): void {
    this.#socket.send(`${JSON.stringify(frame)}\n`);
  }
  sendRaw(text: string): void {
    this.#socket.send(text);
  }
  chunk(requestId: unknown, values: unknown[]): void {
    this.send({ _tag: "Chunk", requestId, values });
  }
  succeed(requestId: unknown, value: unknown): void {
    this.send({ _tag: "Exit", requestId, exit: { _tag: "Success", value } });
  }
  fail(requestId: unknown, error: Record<string, unknown>): void {
    this.send({ _tag: "Exit", requestId, exit: { _tag: "Failure", cause: [{ _tag: "Fail", error: { _tag: "FinError", ...error } }] } });
  }
  /** Drops the connection without a close handshake (a lost network). */
  drop(): void {
    this.#socket.terminate();
  }
  close(): void {
    this.#socket.close();
  }
  /** The received frames once `pred` holds of them. */
  async until(pred: (frames: Frame[]) => boolean, timeoutMs = 2_000): Promise<Frame[]> {
    const deadline = Date.now() + timeoutMs;
    while (!pred(this.received)) {
      if (Date.now() > deadline) throw new Error(`timed out; received ${JSON.stringify(this.received)}`);
      await new Promise<void>((resolve) => {
        const t = setTimeout(resolve, 20);
        this.#waiters.push(() => (clearTimeout(t), resolve()));
      });
    }
    return this.received;
  }
}

export interface ScriptedServer {
  /** `ws://127.0.0.1:<port>/rpc`. */
  readonly url: string;
  readonly port: number;
  readonly conns: Conn[];
  /** The `n`-th accepted connection (0-based), once it is. */
  conn(n?: number): Promise<Conn>;
  stop(): Promise<void>;
}

export interface ScriptedServerOptions {
  /** The server's protocol range (default `finisherd`'s). */
  readonly range?: Range;
  /** Called for every `Request` frame; default: no answer. */
  readonly onRequest?: (conn: Conn, req: Frame) => void;
}

export async function startWsServer(opts: ScriptedServerOptions = {}): Promise<ScriptedServer> {
  const range = opts.range ?? SERVER_PROTOCOL;
  const onRequest = opts.onRequest ?? (() => undefined);
  const conns: Conn[] = [];
  let wake: (() => void) | undefined;
  const http = createServer((req, res) => {
    // `http/front.ts`: a plain request for `/rpc` answers 426 with the range.
    const status = req.url === "/rpc" ? 426 : 404;
    res.writeHead(status, { "Content-Type": "application/json", "Access-Control-Allow-Origin": "*" });
    res.end(status === 426 ? JSON.stringify({ protocol: range }) : "");
  });
  const wss = new ws.WebSocketServer({ noServer: true, handleProtocols: (offers) => chooseProtocol(offers, range) ?? false });
  http.on("upgrade", (req: IncomingMessage, socket: Duplex, head: Buffer) => {
    const raw = req.headers["sec-websocket-protocol"];
    const offered = (Array.isArray(raw) ? raw.join(",") : (raw ?? "")).split(",").map((p) => p.trim()).filter((p) => p.length > 0);
    if (chooseProtocol(offered, range) === undefined) {
      // `upgrade.ts` `refuse` of `versionRefusal`'s answer: the newest version named, the body.
      const refusal = versionRefusal(range);
      const text = JSON.stringify(refusal.body);
      const head426 = [
        `HTTP/1.1 ${refusal.status} Upgrade Required`,
        "Connection: close",
        `Sec-WebSocket-Protocol: finisher.v${range.max}`,
        "Upgrade: websocket",
        "Content-Type: application/json",
        `Content-Length: ${Buffer.byteLength(text)}`,
      ];
      socket.end(`${head426.join("\r\n")}\r\n\r\n${text}`);
      return;
    }
    wss.handleUpgrade(req, socket, head, (s) => {
      conns.push(new Conn(s, offered, onRequest));
      wake?.();
    });
  });
  await new Promise<void>((resolve) => http.listen(0, "127.0.0.1", resolve));
  const port = (http.address() as AddressInfo).port;
  return {
    url: `ws://127.0.0.1:${port}/rpc`,
    port,
    conns,
    async conn(n = 0) {
      const deadline = Date.now() + 2_000;
      while (conns[n] === undefined) {
        if (Date.now() > deadline) throw new Error(`no connection ${n}; ${conns.length} accepted`);
        await new Promise<void>((resolve) => {
          const t = setTimeout(resolve, 20);
          wake = () => (clearTimeout(t), resolve());
        });
      }
      return conns[n]!;
    },
    async stop() {
      for (const c of conns) c.drop();
      wss.close();
      http.closeAllConnections();
      await new Promise<void>((resolve) => http.close(() => resolve()));
    },
  };
}
