// 6F Task 16: `PreviewRpc` across a `MessagePort` (`rpc/port.ts`): the render worker calls the
// main thread's RPC client, unary and streaming, with errors and aborts carried through.
import { MessageChannel } from "node:worker_threads";
import { afterEach, describe, expect, it } from "vitest";
import { portRpc, servePort } from "../src/rpc/port.ts";
import { finErr } from "./support/fake-rpc.ts";

const opened: Array<{ close(): void }> = [];
afterEach(() => {
  for (const p of opened.splice(0)) p.close();
});

function pair(rpc: Record<string, unknown>) {
  const { port1, port2 } = new MessageChannel();
  opened.push(port1, port2);
  const stop = servePort(port1 as unknown as MessagePort, rpc);
  return { client: portRpc(port2 as unknown as MessagePort), stop };
}

describe("rpc over a port", () => {
  it("unary_calls_and_errors_cross", async () => {
    const { client } = pair({
      mediaUrl: async (p: { key: string }) => ({ url: `/media/${p.key}`, expiresAt: 5 }),
      mediaPcm: async () => {
        throw finErr("NOT_FOUND", { asset: "a9" });
      },
      // 6F Task 17: the Lottie verdict the compositor provider asks from the render worker.
      mediaTemplateVerdict: async (p: { asset: string; side?: number }) => ({ state: "pass", blake3: p.asset, side: p.side ?? 256 }),
      // #860: the SVG verdict the compositor provider asks from the render worker.
      mediaSvgVerdict: async (p: { asset: string }) => ({ state: "checking", blake3: p.asset }),
    });
    expect(await client.mediaUrl({ key: "k1", file: "proxy.mp4" })).toEqual({ url: "/media/k1", expiresAt: 5 });
    expect(await client.mediaTemplateVerdict({ projectId: "p1", asset: "lt1", side: 1024 })).toEqual({ state: "pass", blake3: "lt1", side: 1024 });
    expect(await client.mediaSvgVerdict({ projectId: "p1", asset: "s1" })).toEqual({ state: "checking", blake3: "s1" });
    await expect(client.mediaPcm({ projectId: "p1", asset: "a9" })).rejects.toEqual({ code: "NOT_FOUND", message: "NOT_FOUND", details: { asset: "a9" } });
    // A method the main side lacks is a transport failure (no `code`), never a coded error.
    const e = await client.mediaProxy({ projectId: "p1", asset: "a1" } as never).catch((x: unknown) => x);
    expect(e).toBeInstanceOf(Error);
  });

  it("streams_cross_and_abort_stops_the_source", async () => {
    let stopped = false;
    const { client } = pair({
      jobsWatch: (_p: unknown, signal: AbortSignal) =>
        (async function* () {
          signal.addEventListener("abort", () => (stopped = true));
          yield { n: 1 };
          yield { n: 2 };
          await new Promise((r) => setTimeout(r, 1_000));
          yield { n: 3 };
        })(),
    });
    const ac = new AbortController();
    const got: unknown[] = [];
    for await (const e of client.jobsWatch({ ids: ["j1"] }, ac.signal)) {
      got.push(e);
      if (got.length === 2) ac.abort();
    }
    expect(got).toEqual([{ n: 1 }, { n: 2 }]);
    await new Promise((r) => setTimeout(r, 20));
    expect(stopped).toBe(true);
  });

  it("a_stream_error_ends_the_iterable_with_it", async () => {
    const { client } = pair({
      opsSubscribe: () =>
        (async function* () {
          yield { rev: 1 };
          throw finErr("HISTORY_REWOUND");
        })(),
    });
    const got: unknown[] = [];
    const err = await (async () => {
      for await (const e of client.opsSubscribe({ projectId: "p1", branch: "main", fromRev: 0 } as never, new AbortController().signal)) got.push(e);
    })().catch((x: unknown) => x);
    expect(got).toEqual([{ rev: 1 }]);
    expect(err).toMatchObject({ code: "HISTORY_REWOUND" });
  });
});
