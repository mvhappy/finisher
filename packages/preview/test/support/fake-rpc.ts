/** A scripted `PreviewRpc` and a fake wasm `Session`, for the session and capability tests. */
import type { CommittedTx } from "@finisher/core-types";
import type { FinErrorLike, JobWatchEvent, MediaProxyResult, MediaUrlParams, MediaUrlResult, OpsSubscribeParams, PreviewRpc, SnapshotGetParams, SnapshotGetResult } from "../../src/session/rpc.ts";

/** One live `ops.subscribe` call: push items, end it or fail it from the test. */
export class FakeStream {
  readonly aborted: Promise<void>;
  isAborted = false;
  #queue: Array<{ item: CommittedTx } | { end: true } | { error: unknown }> = [];
  #wake: (() => void) | null = null;
  readonly params: OpsSubscribeParams;
  constructor(params: OpsSubscribeParams, signal: AbortSignal) {
    this.params = params;
    this.aborted = new Promise((resolve) =>
      signal.addEventListener("abort", () => {
        this.isAborted = true;
        this.#wake?.();
        resolve();
      }),
    );
  }
  push(rev: number): void {
    this.#queue.push({ item: tx(rev) });
    this.#wake?.();
  }
  end(): void {
    this.#queue.push({ end: true });
    this.#wake?.();
  }
  fail(error: unknown): void {
    this.#queue.push({ error });
    this.#wake?.();
  }
  async *iterate(): AsyncGenerator<CommittedTx> {
    for (;;) {
      const next = this.#queue.shift();
      if (next === undefined) {
        if (this.isAborted) return;
        await new Promise<void>((r) => (this.#wake = r));
        this.#wake = null;
        continue;
      }
      if ("end" in next) return;
      if ("error" in next) throw next.error;
      yield next.item;
    }
  }
}

export const tx = (rev: number): CommittedTx => ({ rev, id: `tx${rev}` }) as unknown as CommittedTx;

export const gen = (n: number, incarnation = "inc-1") => ({ incarnation, n });

export function finErr(code: string, details: Record<string, unknown> = {}): FinErrorLike {
  return { code, message: code, details };
}

export class FakeRpc implements PreviewRpc {
  readonly snapshotCalls: SnapshotGetParams[] = [];
  readonly streams: FakeStream[] = [];
  readonly urlCalls: MediaUrlParams[] = [];
  /** Answers of `snapshotGet`, consumed in order (the last one repeats); an `Error`-like is thrown, `"hang"` never settles. */
  snapshots: Array<SnapshotGetResult | FinErrorLike | Error | "hang"> = [];
  mintUrl: (p: MediaUrlParams, n: number) => MediaUrlResult | Promise<MediaUrlResult> = () => {
    throw new Error("no mintUrl");
  };
  async snapshotGet(p: SnapshotGetParams): Promise<SnapshotGetResult> {
    this.snapshotCalls.push(p);
    const i = Math.min(this.snapshotCalls.length - 1, this.snapshots.length - 1);
    const answer = this.snapshots[i];
    if (answer === undefined) throw new Error("no snapshot scripted");
    if (answer === "hang") return new Promise<never>(() => {});
    if (answer instanceof Error || "code" in answer) throw answer;
    return answer;
  }
  opsSubscribe(p: OpsSubscribeParams, signal: AbortSignal): AsyncIterable<CommittedTx> {
    const s = new FakeStream(p, signal);
    this.streams.push(s);
    return s.iterate();
  }
  async mediaUrl(p: MediaUrlParams): Promise<MediaUrlResult> {
    this.urlCalls.push(p);
    return this.mintUrl(p, this.urlCalls.length);
  }
  async mediaProxy(): Promise<MediaProxyResult> {
    throw new Error("no media.proxy here (the decoder pool's tests have their own fake)");
  }
  jobsWatch(): AsyncIterable<JobWatchEvent> {
    throw new Error("no jobs.watch here (the decoder pool's tests have their own fake)");
  }
  async mediaPcm(): Promise<never> {
    throw new Error("no media.pcm here (the feeder's tests have their own fake)");
  }
  async mediaPreviewFrames(): Promise<never> {
    throw new Error("no media.previewFrames here (the provider's tests have their own fake)");
  }
  async mediaTemplateVerdict(): Promise<never> {
    throw new Error("no media.templateVerdict here (the Lottie host's tests take verdicts as given)");
  }

  async fontsUrl(): Promise<never> {
    throw new Error("no fonts.url here (the compositor provider's tests give their own)");
  }
}

/** A `SessionHandle` over `{project: string}` JSON: apply takes only `rev + 1`, as the wasm one. */
export class FakeSession {
  readonly applied: number[] = [];
  freed = false;
  rev: number;
  readonly project: string;
  readonly generation: string | undefined;
  constructor(project: string, rev: number, generation: string | undefined) {
    this.project = project;
    this.rev = rev;
    this.generation = generation;
  }
  apply(json: string): number {
    const got = (JSON.parse(json) as { rev: number }).rev;
    if (got !== this.rev + 1) throw finErr("REV_GAP", { have: this.rev, got });
    this.rev = got;
    this.applied.push(got);
    return got;
  }
  free(): void {
    this.freed = true;
  }
}

export function fakeFactory(): { sessions: FakeSession[]; fromSnapshot: (p: string, r: number, g: string | undefined) => FakeSession } {
  const sessions: FakeSession[] = [];
  return {
    sessions,
    fromSnapshot: (p, r, g) => {
      const s = new FakeSession(JSON.parse(p) as string, r, g);
      sessions.push(s);
      return s;
    },
  };
}
