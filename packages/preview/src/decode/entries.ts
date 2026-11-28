/**
 * The proxies the decoder pool reads (6F Decisions 8, 9, 11): per (asset, tier), the cache entry
 * `media.proxy {tier, codec, wait: false}` names, opened once and shared by every reader of the
 * asset: its `proxy.mp4` as a `GopFetcher` (byte ranges through `CapUrls`) and its `table.bin`
 * as `fin-wasm`'s `SourceFrames` (the one sampling rule, `frame_at`).
 *
 * - `PROXY_UNAVAILABLE` (still `making`): a notice, the job watched (`jobs.watch`) and the entry
 *   asked for again when it ends (`onReady`); without a job, again after [`RETRY_MS`]. After a
 *   second job that ends without succeeding the entry stays `PROXY_UNAVAILABLE` (no more asking).
 * - An entry that fails to open is reported and asked for again after [`RETRY_MS`].
 * - Codec (Decision 8): a pool that accepts H.264 names no codec and takes the server's own proxy
 *   (H.264 where the server has a hardware encoder, else AV1; asking for H.264 would only start
 *   making one: 6F Task 25, spec §31.1); one that does not, or an asset sent to AV1, asks for AV1.
 *   The entry's codec is the answer's. An H.264 entry whose config the browser refuses is asked
 *   for again as AV1 (`fallBack`, which the pool also calls when a first GOP fails), and so is a
 *   server's H.264 encode refusal; the asset stays on AV1.
 */
import type { JobState } from "@finisher/contracts";
import type { CapTarget } from "../session/cap-urls.ts";
import { type FinErrorLike, finError, isFinError, type PreviewRpc } from "../session/rpc.ts";
import type { IsConfigSupported, ProxyCodec } from "../probe.ts";
import { capBytes, type DemuxLike, GopFetcher, type RangeReader, type Tier } from "./gop-fetcher.ts";

/** The calls the pool makes: `PreviewRpc`'s. */
export type DecodeRpc = Pick<PreviewRpc, "mediaProxy" | "jobsWatch">;

/** What the pool reads bytes through: `CapUrls`. */
export interface PoolCaps extends RangeReader {
  readAll(target: CapTarget, signal?: AbortSignal): Promise<Uint8Array>;
}

/** What the pool uses of `fin-wasm`'s `SourceFrames` (`frameAt` → `[index, outOfRange]`). */
export interface SourceFramesLike {
  frameAt(num: number, den: number): Float64Array;
  free(): void;
}

export interface CodecFallback {
  readonly asset: string;
  readonly tier: Tier;
  readonly from: "h264";
  /** `encode`: the server has no encoder for H.264 (`media.proxy`'s `CODEC_UNAVAILABLE`). */
  readonly reason: "configure" | "decode" | "encode";
}

export interface Entry {
  readonly asset: string;
  readonly tier: Tier;
  readonly key: string;
  readonly codec: ProxyCodec;
  readonly fetcher: GopFetcher;
  readonly frames: SourceFramesLike;
  readonly config: VideoDecoderConfig;
}

export type EntryState = { readonly s: "ready"; readonly entry: Entry } | { readonly s: "making" } | { readonly s: "failed"; readonly error: FinErrorLike };

export interface EntriesOptions {
  readonly rpc: DecodeRpc;
  readonly caps: PoolCaps;
  readonly projectId: string;
  readonly branch?: string;
  readonly codec: ProxyCodec;
  readonly createDemux: (len: number, key: string) => DemuxLike;
  readonly createSourceFrames: (tableBin: Uint8Array) => SourceFramesLike;
  readonly isConfigSupported: IsConfigSupported | undefined;
  readonly signal: AbortSignal;
  readonly notice: (n: FinErrorLike) => void;
  readonly onReady: (asset: string, tier: Tier) => void;
  readonly onFallback: (f: CodecFallback) => void;
}

/** A `PROXY_UNAVAILABLE` with no job to watch, or an entry that failed to open, is asked again after this long. */
export const RETRY_MS = 2_000;
export const PROXY_FILE = "proxy.mp4";
export const TABLE_FILE = "table.bin";
const ENDED: ReadonlySet<JobState> = new Set<JobState>(["succeeded", "failed", "cancelled", "interrupted"]);

type Slot = { s: "none" } | { s: "resolving"; p: Promise<void> } | EntryState;

export class ProxyEntries {
  readonly #o: EntriesOptions;
  readonly #slots = new Map<string, Slot>();
  readonly #av1Only = new Set<string>();
  /** Proxy jobs of each (asset, tier) that ended without succeeding. */
  readonly #jobFailures = new Map<string, number>();
  readonly fallbacks: CodecFallback[] = [];

  constructor(o: EntriesOptions) {
    this.#o = o;
  }

  /** The entry of `asset` at `tier`, asked for (once at a time) when there is none yet. */
  async get(asset: string, tier: Tier): Promise<EntryState> {
    const id = `${asset}\n${tier}`;
    let slot = this.#slots.get(id) ?? { s: "none" };
    if (slot.s === "none") {
      const p = this.#open(id, asset, tier).catch((e: unknown) => this.#failed(id, e));
      slot = { s: "resolving", p };
      this.#slots.set(id, slot);
    }
    if (slot.s === "resolving") {
      await slot.p;
      return this.get(asset, tier);
    }
    return slot;
  }

  /** The codecs of the entries open now (the answers' own), for the pool's report. */
  openCodecs(): ProxyCodec[] {
    const out = new Set<ProxyCodec>();
    for (const slot of this.#slots.values()) if (slot.s === "ready") out.add(slot.entry.codec);
    return [...out];
  }

  /** `asset` is AV1 from now on: its H.264 entries are freed (the pool drops their readers' lanes). */
  fallBack(asset: string, tier: Tier, reason: CodecFallback["reason"]): void {
    this.#av1Only.add(asset);
    const f: CodecFallback = { asset, tier, from: "h264", reason };
    this.fallbacks.push(f);
    for (const [id, slot] of this.#slots) {
      if (slot.s === "ready" && slot.entry.asset === asset && slot.entry.codec === "h264") {
        this.#free(slot.entry);
        this.#slots.set(id, { s: "none" });
      }
    }
    this.#o.onFallback(f);
  }

  close(): void {
    for (const slot of this.#slots.values()) if (slot.s === "ready") this.#free(slot.entry);
    this.#slots.clear();
  }

  #free(e: Entry): void {
    e.fetcher.free();
    e.frames.free();
  }

  #failed(id: string, e: unknown): void {
    if (this.#o.signal.aborted) return;
    const error = isFinError(e) ? e : finError("INTERNAL", e instanceof Error ? e.message : String(e));
    const failed: Slot = { s: "failed", error };
    this.#slots.set(id, failed);
    this.#o.notice(error);
    // A failure may pass (a lost connection, a fetch refused under load): a later seek asks again.
    setTimeout(() => {
      if (this.#slots.get(id) === failed) this.#slots.set(id, { s: "none" });
    }, RETRY_MS);
  }

  /** Asks for the entry and opens it; an H.264 config the browser refuses is asked again as AV1. */
  async #open(id: string, asset: string, tier: Tier): Promise<void> {
    const { rpc, projectId, branch, signal } = this.#o;
    for (;;) {
      // H.264 accepted: the server's own proxy (no `codec`); else AV1, by name.
      const serverOwn = !this.#av1Only.has(asset) && this.#o.codec === "h264";
      let r;
      try {
        r = await rpc.mediaProxy({ projectId, asset, ...(branch === undefined ? {} : { branch }), tier, ...(serverOwn ? {} : { codec: "av1" as const }), wait: false });
      } catch (e) {
        if (isFinError(e) && e.code === "PROXY_UNAVAILABLE") return this.#making(id, asset, tier, (e.details as { job?: unknown } | undefined)?.job);
        // The server cannot make an H.264 proxy (no H.264 encoder, `encodeRefusal`): the asset is
        // asked for as AV1. A source no backend decodes (`direction: decode`) is not helped by that.
        if (serverOwn && isFinError(e) && e.code === "CODEC_UNAVAILABLE" && h264EncodeRefusal(e.details)) {
          this.fallBack(asset, tier, "encode");
          continue;
        }
        throw e;
      }
      if (r.state !== "ready") return this.#making(id, asset, tier, r.job);
      const fetcher = await GopFetcher.open(capBytes(this.#o.caps, { key: r.key, file: PROXY_FILE }), (len) => this.#o.createDemux(len, r.key), signal);
      try {
        const config: VideoDecoderConfig = { codec: fetcher.codec, description: fetcher.description, codedWidth: fetcher.codedWidth, codedHeight: fetcher.codedHeight };
        const entryCodec: ProxyCodec = r.codec === "h264" ? "h264" : "av1";
        if (entryCodec === "h264" && !(await this.#supported(config))) {
          fetcher.free();
          this.fallBack(asset, tier, "configure");
          continue;
        }
        const frames = this.#o.createSourceFrames(await this.#o.caps.readAll({ key: r.key, file: TABLE_FILE }, signal));
        if (signal.aborted) {
          frames.free();
          throw new DOMException("the decoder pool closed", "AbortError");
        }
        this.#slots.set(id, { s: "ready", entry: { asset, tier, key: r.key, codec: entryCodec, fetcher, frames, config } });
        return;
      } catch (e) {
        fetcher.free();
        throw e;
      }
    }
  }

  async #supported(config: VideoDecoderConfig): Promise<boolean> {
    const ask = this.#o.isConfigSupported;
    if (ask === undefined) return true;
    try {
      return (await ask(config)).supported === true;
    } catch {
      return false;
    }
  }

  /** The entry is being made: a notice, and the job watched (or a retry later) to ask again. */
  #making(id: string, asset: string, tier: Tier, job: unknown): void {
    const making: Slot = { s: "making" };
    this.#slots.set(id, making);
    this.#o.notice(finError("PROXY_UNAVAILABLE", `the ${tier} proxy of asset ${asset} is being made`, { asset, tier, ...(typeof job === "string" ? { job } : {}) }, "the last good frame stays up until it is ready"));
    const again = (): void => {
      if (this.#o.signal.aborted || this.#slots.get(id) !== making) return;
      this.#slots.set(id, { s: "none" });
      void this.get(asset, tier).then((st) => {
        if (st.s === "ready") this.#o.onReady(asset, tier);
      });
    };
    if (typeof job !== "string") {
      setTimeout(again, RETRY_MS);
      return;
    }
    void (async () => {
      let ended: string | undefined;
      try {
        for await (const e of this.#o.rpc.jobsWatch({ ids: [job] }, this.#o.signal)) {
          if (e.jobView.id === job && ENDED.has(e.jobView.state as JobState)) {
            ended = e.jobView.state;
            break;
          }
        }
      } catch {
        // A watch that failed (a lost connection): ask again all the same.
      }
      // A job that did not succeed is asked for once more; a second such job ends the asking.
      if (ended !== undefined && ended !== "succeeded" && (this.#jobFailures.get(id) ?? 0) >= 1) {
        if (this.#o.signal.aborted || this.#slots.get(id) !== making) return;
        const error = finError("PROXY_UNAVAILABLE", `the ${tier} proxy of asset ${asset} could not be made`, { asset, tier, job, state: ended }, "see the job's error (fin jobs get), then make the proxy again");
        this.#slots.set(id, { s: "failed", error });
        this.#o.notice(error);
        return;
      }
      if (ended !== undefined && ended !== "succeeded") this.#jobFailures.set(id, (this.#jobFailures.get(id) ?? 0) + 1);
      again();
    })();
  }
}

/** `CODEC_UNAVAILABLE`'s details when the server has no H.264 encoder (`{codec: h264, direction: encode}`). */
function h264EncodeRefusal(details: unknown): boolean {
  const d = details as { codec?: unknown; direction?: unknown } | undefined;
  return d?.direction === "encode" && d.codec === "h264";
}
