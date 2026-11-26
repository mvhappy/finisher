import { describe, expect, it, vi } from "vitest";
import { CapUrls, type CapTarget } from "../src/session/cap-urls.ts";
import { FakeRpc } from "./support/fake-rpc.ts";

const TTL = 600_000;

function setup(extra: { fetch?: typeof fetch } = {}) {
  const rpc = new FakeRpc();
  const clock = { t: 1_000_000 };
  rpc.mintUrl = (p, n) => ({ url: `/media/cap/tok${n}/${"file" in p ? p.file : "asset"}`, expiresAt: clock.t + TTL });
  const urls = new CapUrls({ rpc, baseUrl: "http://h.test", now: () => clock.t, ...(extra.fetch ? { fetch: extra.fetch } : {}) });
  return { rpc, clock, urls };
}
const entry = (n: number): CapTarget => ({ key: `k${n}`, file: "proxy.mp4" });

describe("CapUrls", () => {
  it("cap_urls_48_lru", async () => {
    const { rpc, urls } = setup();
    for (let i = 0; i < 48; i++) await urls.url(entry(i));
    expect(urls.size).toBe(48);
    await urls.url(entry(0)); // 0 is now the most recently used; 1 is the oldest
    expect(rpc.urlCalls).toHaveLength(48);
    await urls.url(entry(48)); // the 49th drops the least recently used: 1
    expect(urls.size).toBe(48);
    expect(rpc.urlCalls).toHaveLength(49);
    await urls.url(entry(0));
    await urls.url(entry(2));
    expect(rpc.urlCalls).toHaveLength(49); // both still held
    await urls.url(entry(1));
    expect(rpc.urlCalls).toHaveLength(50); // 1 was dropped, minted again
  });

  it("cap_urls_renew_before_expiry", async () => {
    const { rpc, clock, urls } = setup();
    const first = await urls.url(entry(1));
    expect(first).toBe("http://h.test/media/cap/tok1/proxy.mp4");
    clock.t += TTL - 61_000; // 61 s left: still good
    expect(await urls.url(entry(1))).toBe(first);
    expect(rpc.urlCalls).toHaveLength(1);
    clock.t += 2_000; // 59 s left: re-minted
    const second = await urls.url(entry(1));
    expect(second).toBe("http://h.test/media/cap/tok2/proxy.mp4");
    expect(rpc.urlCalls).toHaveLength(2);
  });

  it("concurrent_requests_for_one_target_mint_once", async () => {
    const { rpc, urls } = setup();
    const all = await Promise.all([urls.url(entry(1)), urls.url(entry(1)), urls.url(entry(1))]);
    expect(new Set(all).size).toBe(1);
    expect(rpc.urlCalls).toHaveLength(1);
  });

  it("asset_and_entry_targets_are_told_apart", async () => {
    const { rpc, urls } = setup();
    await urls.url({ projectId: "p", asset: "a1", branch: "main" });
    await urls.url({ projectId: "p", asset: "a1" });
    await urls.url({ projectId: "p", asset: "a1", branch: "main" });
    expect(rpc.urlCalls).toEqual([
      { projectId: "p", asset: "a1", branch: "main" },
      { projectId: "p", asset: "a1" },
    ]);
  });

  it("cap_urls_reissue_once_on_404_then_error", async () => {
    const seen: string[] = [];
    const answers = [404, 404];
    const fetchFn = (async (input: string | URL | Request) => {
      seen.push(String(input));
      return new Response("", { status: answers.shift() ?? 200 });
    }) as typeof fetch;
    const { rpc, urls } = setup({ fetch: fetchFn });
    await expect(urls.readRange(entry(1), 0, 10)).rejects.toMatchObject({ code: "NOT_FOUND" });
    expect(seen).toEqual(["http://h.test/media/cap/tok1/proxy.mp4", "http://h.test/media/cap/tok2/proxy.mp4"]);
    expect(rpc.urlCalls).toHaveLength(2);
  });

  it("a_404_then_success_returns_the_bytes_and_keeps_the_new_token", async () => {
    const statuses = [404, 206];
    const urlsSeen: string[] = [];
    const { rpc, urls } = setup({
      fetch: (async (input: string | URL | Request, init?: RequestInit) => {
        urlsSeen.push(String(input));
        expect((init?.headers as Record<string, string>).Range).toBe("bytes=5-9");
        const status = statuses.shift() ?? 206;
        return new Response(status === 404 ? "" : new Uint8Array([5, 6, 7, 8, 9]), { status });
      }) as typeof fetch,
    });
    expect([...(await urls.readRange(entry(1), 5, 10))]).toEqual([5, 6, 7, 8, 9]);
    expect(rpc.urlCalls).toHaveLength(2);
    expect(await urls.url(entry(1))).toBe("http://h.test/media/cap/tok2/proxy.mp4");
    expect(rpc.urlCalls).toHaveLength(2);
    expect(urlsSeen).toHaveLength(2);
  });

  it("range_streams_capped_at_6", async () => {
    const gates: Array<() => void> = [];
    let inFlight = 0;
    let peak = 0;
    const { urls } = setup({
      fetch: (async () => {
        inFlight++;
        peak = Math.max(peak, inFlight);
        await new Promise<void>((r) => gates.push(r));
        inFlight--;
        return new Response(new Uint8Array(4), { status: 206 });
      }) as typeof fetch,
    });
    expect(urls.maxStreams).toBe(6);
    const reads = Array.from({ length: 10 }, (_, i) => urls.readRange(entry(i), 0, 4));
    await vi.waitFor(() => expect(gates).toHaveLength(6));
    await new Promise((r) => setTimeout(r, 10));
    expect(gates).toHaveLength(6); // the other four wait for a slot
    expect(peak).toBe(6);
    gates.splice(0).forEach((g) => g()); // the first six finish; four more start
    await vi.waitFor(() => expect(gates).toHaveLength(4));
    gates.splice(0).forEach((g) => g());
    await Promise.all(reads);
    expect(peak).toBe(6);
    expect(urls.activeStreams).toBe(0);
  });

  it("a_failed_read_frees_its_stream_slot", async () => {
    const { urls } = setup({ fetch: (async () => { throw new Error("net"); }) as typeof fetch });
    for (let i = 0; i < 8; i++) await expect(urls.readRange(entry(i), 0, 4)).rejects.toThrow("net");
    expect(urls.activeStreams).toBe(0);
  });
});

describe("CapUrls aborts", () => {
  it("an_aborted_waiting_read_leaves_the_queue_and_mints_nothing", async () => {
    const gates: Array<() => void> = [];
    const rpc = new FakeRpc();
    rpc.mintUrl = (p, n) => ({ url: `/media/cap/tok${n}/${"file" in p ? p.file : "asset"}`, expiresAt: 1e15 });
    const urls = new CapUrls({
      rpc,
      baseUrl: "http://h.test",
      maxStreams: 1,
      fetch: (async () => {
        await new Promise<void>((r) => gates.push(r));
        return new Response(new Uint8Array(4), { status: 206 });
      }) as typeof fetch,
    });
    const first = urls.readRange(entry(1), 0, 4);
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    const ac = new AbortController();
    const second = urls.readRange(entry(2), 0, 4, ac.signal);
    ac.abort(new Error("seeked away"));
    await expect(second).rejects.toThrow("seeked away");
    gates.shift()?.();
    await first;
    expect(urls.activeStreams).toBe(0);
    // The aborted read took no slot and minted no URL; the next read starts at once.
    const third = urls.readRange(entry(3), 0, 4);
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    gates.shift()?.();
    await third;
    expect(rpc.urlCalls.map((p) => ("key" in p ? p.key : null))).toEqual(["k1", "k3"]);
  });

  it("a_read_aborted_before_it_starts_mints_nothing", async () => {
    const { rpc, urls } = setup({ fetch: (async () => new Response(new Uint8Array(4), { status: 206 })) as typeof fetch });
    const ac = new AbortController();
    ac.abort(new Error("gone"));
    await expect(urls.readAll(entry(1), ac.signal)).rejects.toThrow("gone");
    expect(rpc.urlCalls).toHaveLength(0);
    expect(urls.activeStreams).toBe(0);
  });

  it("range_read_sized_reads_the_length", async () => {
    // A proxy's head read tells the demux how long the file is (6F Task 13): `Content-Range`'s total.
    const answers: Response[] = [
      new Response(new Uint8Array([1, 2, 3, 4]), { status: 206, headers: { "Content-Range": "bytes 0-3/1000" } }),
      new Response(new Uint8Array(10), { status: 200 }), // a server that ignored the Range header
      new Response(new Uint8Array(2), { status: 206 }), // a 206 with no length
    ];
    const { urls } = setup({ fetch: (async () => answers.shift()!) as typeof fetch });
    expect(await urls.readRangeSized(entry(1), 0, 4)).toEqual({ bytes: new Uint8Array([1, 2, 3, 4]), total: 1000 });
    expect(await urls.readRangeSized(entry(1), 2, 4)).toEqual({ bytes: new Uint8Array(2), total: 10 });
    await expect(urls.readRangeSized(entry(1), 0, 2)).rejects.toMatchObject({ code: "MEDIA_FETCH_FAILED" });
    expect(urls.activeStreams).toBe(0);
  });
});
