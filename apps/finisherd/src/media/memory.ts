// Memory rules of the batch media kinds (6B-1 plan Decision 18, spec §14, through 5C's
// `MemoryRule`): `media.proxy`, `media.thumbs` and `media.probeDeep` on the `batch` priority
// take `min(6 GiB, 25 % of RAM)`, and `min(8 GiB, 35 %)` when the source's display size
// passes 1920 × 1080 (more pixels: a 4K decode, its scaled frames and the encoder's
// lookahead). The caps fit a source at the workers' 16 Mi-sample cap (#224): its frame reader's
// tables (both tracks) peak at 3,264 MiB and hold 2,304 MiB, its audio reader's (the audio track
// alone) peak at up to 1,665 MiB, so a proxy's or a render's readers of it peak near 4 GiB before
// any decode or encode; below 24 GiB (32 GiB for the larger rule) of RAM the fraction binds, and
// a job whose sources' tables pass it is refused before it runs (`media/table-memory.ts`, #224). `media.look` keeps 6A's `MEDIA_MEMORY` (`media.look.ts`): half the RAM up to
// 6 GiB for its warm frame cache, a deviation from §14's interactive row recorded in spec §26.
import type { MemoryRule } from "../jobs/kinds.ts";

/**
 * The cold probes' rule (`media.probe`, `media.exportCheck`, `library.probe`), sized to the
 * workers' 16 Mi-sample cap (#224, the owner's decision of 2026-11-26): a cold worker reading two
 * tracks at it in the worst shapes peaks at 2,702 MiB resident on Linux (`fin-workers`
 * `tests/media_probe_cap.rs`), so 3.5 GiB where the kernel limits it (Linux cgroups). Its heap
 * peaks at 3,264 MiB with a reallocation counted as a copy (`fin_probe::WORKER_HEAP_PEAK`, 3.5 GiB,
 * bounds it), what a Windows job object's commit charge sees, and a sampler may miss a brief
 * peak: 5 GiB there and where the host only samples (macOS, Linux without delegated cgroups). The
 * worker's own address-space limit (4 GiB on Linux, `media_probe.rs` `ADDRESS_SPACE`) bounds it
 * first. The `probe` pool's 2 slots bound `media.probe` and `media.exportCheck` together; a
 * library's `read` pool (2 or 4 slots a volume) bounds its probes.
 */
export const MEDIA_PROBE_MEMORY: MemoryRule = { fixedMiB: 3584, sampledMiB: 5120, commitMiB: 5120 };

export const BATCH_MEMORY: MemoryRule = { ramFraction: 0.25, capMiB: 6144 };
export const BATCH_MEMORY_LARGE: MemoryRule = { ramFraction: 0.35, capMiB: 8192 };

/** The rule for a source of `display` size (unknown: the smaller rule). */
export function mediaBatchMemory(display: { readonly width: number; readonly height: number } | undefined): MemoryRule {
  return display !== undefined && display.width * display.height > 1920 * 1080 ? BATCH_MEMORY_LARGE : BATCH_MEMORY;
}
