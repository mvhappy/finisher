/**
 * `PreviewRpc` across a `MessagePort` (6F Decision 6): the page's RPC client lives on the main
 * thread (the host passes it to `mount`), and the render worker's pieces (the providers, the
 * decoder pool, the audio feeder) call it through this bridge. A method is a unary call (a
 * promise) unless it is one of [`STREAMS`] (an async iterable ended by its `AbortSignal`).
 *
 * Errors keep their shape: a `FinError` (`{code, message, details, fix?, class?}`) crosses as
 * that object; anything else (a transport failure, a method the main side does not have)
 * arrives as an `Error` with no `code`, which the callers treat as retryable.
 *
 * Messages (worker → main): `{rpc: "call", id, method, params}`, `{rpc: "abort", id}`; (main →
 * worker): `{rpc: "ok", id, value}`, `{rpc: "err", id, error}`, `{rpc: "item", id, value}`,
 * `{rpc: "end", id}`. Other messages on the port are left to the port's other listeners.
 */
import { isFinError, type PreviewRpc } from "../session/rpc.ts";

/** The methods that stream. */
export const STREAMS = new Set(["jobsWatch", "opsSubscribe", "patchesSubscribe"]);

type Msg = { rpc: "call"; id: number; method: string; params: unknown } | { rpc: "abort"; id: number } | { rpc: "ok"; id: number; value: unknown } | { rpc: "err"; id: number; error: unknown } | { rpc: "item"; id: number; value: unknown } | { rpc: "end"; id: number };

interface PortLike {
  postMessage(m: unknown): void;
  addEventListener(type: "message", f: (e: MessageEvent) => void): void;
  removeEventListener(type: "message", f: (e: MessageEvent) => void): void;
  start?(): void;
}

/** A plain copy of an error that survives structured cloning with its shape. */
function wire(e: unknown): unknown {
  if (isFinError(e)) return { code: e.code, message: e.message, details: e.details ?? {}, ...(e.fix === undefined ? {} : { fix: e.fix }), ...(e.class === undefined ? {} : { class: e.class }) };
  return { transport: String((e as Error)?.message ?? e) };
}

function unwire(e: unknown): unknown {
  if (isFinError(e)) return e;
  return new Error((e as { transport?: string })?.transport ?? "the RPC bridge failed");
}

/** Serves `rpc`'s methods to the worker on `port`; returns a stop function. */
export function servePort(port: PortLike, rpc: Record<string, unknown>): () => void {
  const streams = new Map<number, AbortController>();
  const onMessage = (e: MessageEvent): void => {
    const m = e.data as Msg;
    if (m === null || typeof m !== "object" || !("rpc" in m)) return;
    if (m.rpc === "abort") {
      streams.get(m.id)?.abort();
      streams.delete(m.id);
      return;
    }
    if (m.rpc !== "call") return;
    const f = rpc[m.method];
    if (typeof f !== "function") {
      port.postMessage({ rpc: "err", id: m.id, error: { transport: `no ${m.method} on the main side` } });
      return;
    }
    if (STREAMS.has(m.method)) {
      const ac = new AbortController();
      streams.set(m.id, ac);
      void (async () => {
        try {
          for await (const v of (f as (p: unknown, s: AbortSignal) => AsyncIterable<unknown>).call(rpc, m.params, ac.signal)) {
            if (ac.signal.aborted) return;
            port.postMessage({ rpc: "item", id: m.id, value: v });
          }
          if (!ac.signal.aborted) port.postMessage({ rpc: "end", id: m.id });
        } catch (err) {
          if (!ac.signal.aborted) port.postMessage({ rpc: "err", id: m.id, error: wire(err) });
        } finally {
          streams.delete(m.id);
        }
      })();
      return;
    }
    Promise.resolve()
      .then(() => (f as (p: unknown) => Promise<unknown>).call(rpc, m.params))
      .then(
        (value) => port.postMessage({ rpc: "ok", id: m.id, value }),
        (err: unknown) => port.postMessage({ rpc: "err", id: m.id, error: wire(err) }),
      );
  };
  port.addEventListener("message", onMessage);
  port.start?.();
  return () => {
    port.removeEventListener("message", onMessage);
    for (const ac of streams.values()) ac.abort();
    streams.clear();
  };
}

type Calls = Pick<PreviewRpc, "snapshotGet" | "opsSubscribe" | "mediaUrl" | "mediaProxy" | "jobsWatch" | "mediaPcm" | "mediaPreviewFrames" | "mediaTemplateVerdict" | "mediaSvgVerdict" | "fontsUrl">;

/** The worker's side: `PreviewRpc` whose calls are answered by `servePort` across `port`. */
export function portRpc(port: PortLike): Calls {
  let next = 1;
  const unary = new Map<number, { ok(v: unknown): void; err(e: unknown): void }>();
  const streams = new Map<number, (m: Msg) => void>();
  port.addEventListener("message", (e: MessageEvent) => {
    const m = e.data as Msg;
    if (m === null || typeof m !== "object" || !("rpc" in m) || m.rpc === "call" || m.rpc === "abort") return;
    const s = streams.get(m.id);
    if (s !== undefined) return s(m);
    const u = unary.get(m.id);
    if (u === undefined) return;
    unary.delete(m.id);
    if (m.rpc === "ok") u.ok(m.value);
    else if (m.rpc === "err") u.err(unwire(m.error));
  });
  port.start?.();
  const call = (method: string) => (params: unknown) =>
    new Promise((ok, err) => {
      const id = next++;
      unary.set(id, { ok, err });
      port.postMessage({ rpc: "call", id, method, params });
    });
  const stream = (method: string) =>
    async function* (params: unknown, signal: AbortSignal): AsyncGenerator<unknown> {
      if (signal.aborted) return;
      const id = next++;
      const queue: Msg[] = [];
      let wake: (() => void) | undefined;
      streams.set(id, (m) => {
        queue.push(m);
        wake?.();
      });
      const onAbort = (): void => {
        port.postMessage({ rpc: "abort", id });
        wake?.();
      };
      signal.addEventListener("abort", onAbort);
      port.postMessage({ rpc: "call", id, method, params });
      try {
        for (;;) {
          if (signal.aborted) return;
          const m = queue.shift();
          if (m === undefined) {
            await new Promise<void>((r) => (wake = r));
            wake = undefined;
            continue;
          }
          if (m.rpc === "item") yield m.value;
          else if (m.rpc === "end") return;
          else if (m.rpc === "err") throw unwire(m.error);
        }
      } finally {
        signal.removeEventListener("abort", onAbort);
        streams.delete(id);
      }
    };
  return {
    snapshotGet: call("snapshotGet"),
    opsSubscribe: stream("opsSubscribe"),
    mediaUrl: call("mediaUrl"),
    mediaProxy: call("mediaProxy"),
    jobsWatch: stream("jobsWatch"),
    mediaPcm: call("mediaPcm"),
    mediaPreviewFrames: call("mediaPreviewFrames"),
    mediaTemplateVerdict: call("mediaTemplateVerdict"),
    mediaSvgVerdict: call("mediaSvgVerdict"),
    fontsUrl: call("fontsUrl"),
  } as Calls;
}
