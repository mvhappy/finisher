// Small helpers of the compositor provider (`compositor-provider.ts`).
import type { CompositorOptions, WasmCompositor } from "./compositor-types.ts";
import type { Adapter } from "./provider.ts";
import type { FinErrorLike } from "./session/rpc.ts";

/** What the helpers use of `fin-wasm`'s `Compositor`. */
interface Freeable {
  free(): void;
  adapterJson(): string;
}

/** Lower-case hex of `b`. */
export const hex = (b: ArrayBuffer): string => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");

/** Frees `c`; one a failed render left borrowed is let go. */
export function freeQuietly(c: Pick<Freeable, "free">): void {
  try {
    c.free();
  } catch {
    // Borrowed by the render that failed.
  }
}

/** A capability URL's bytes, fetched against the worker's origin; `signal` aborts the fetch and its body. */
export async function fetchBytes(url: string, signal?: AbortSignal): Promise<Uint8Array> {
  const origin = (globalThis as { location?: { origin: string } }).location?.origin ?? "http://localhost";
  const res = await fetch(new URL(url, origin), signal === undefined ? {} : { signal });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

/** The adapter `c` reports, as a provider's report names it. */
export function adapterOf(c: Pick<Freeable, "adapterJson">): Adapter {
  const a = JSON.parse(c.adapterJson()) as { vendor?: number; device?: number; name?: string };
  return { vendor: a.vendor ?? 0, device: a.device ?? 0, description: a.name ?? "" };
}

/** A rational time (`n` or `n/d`) as its numerator and denominator. */
export const parseQ = (s: string): { num: number; den: number } => {
  const [n, d = "1"] = s.split("/");
  return { num: Number(n), den: Number(d) };
};

/** `e` when it is a Fin error. */
export const finError = (e: unknown): FinErrorLike | undefined => (typeof e === "object" && e !== null && typeof (e as FinErrorLike).code === "string" ? (e as FinErrorLike) : undefined);

/** What a draw on a closed compositor provider rejects with. */
export const CLOSED = { code: "INTERNAL", message: "draw on a closed provider", details: { where: "compositorProvider" } } as const;

/** A compositor on `o.canvas`, warmed; `taken` is told once the canvas is its (review B1). A compositor that fails is freed. */
export async function openOn(o: CompositorOptions, taken: (() => void) | undefined): Promise<WasmCompositor> {
  const c = await o.glue.Compositor.open(o.canvasFormat);
  try {
    c.attachCanvas(o.canvas);
    taken?.();
    await c.warm();
    return c;
  } catch (e) {
    freeQuietly(c);
    throw e;
  }
}
