// The memory preflight of the batch media kinds (#224, the owner's decision of 2026-11-26): a
// worker reads up to 16 Mi samples a track, and a source near that costs its readers several GiB
// of sample tables, more than a media job's memory rule gives it on a smaller host (a quarter of
// the RAM, `media/memory.ts`). Such a job is refused before it runs, with what it needs and what
// this machine allows, instead of ending late as a memory failure the engine retries.
//
// The estimate (`tableMemory`): each source's sample counts, from what its probe stored on the
// asset (`sourceTables`), times what a sample costs in the readers the job opens of it, plus a
// fixed base. Readers open one after another (a source's frame reader, then its audio reader;
// `fin-container` builds a file's audio track, then its video track), so what is open at the
// worst moment is every table held plus the largest one's build above its held size. The bytes
// are measured, in release, at 16 Mi samples a track (`fin-probe` `tests/worker_memory.rs`, which
// prints them; spec 6 §6.1's MEDIAIO-2 note, beside `fin_probe::WORKER_HEAP_PEAK`): the video
// track alone (`Demuxer::open_video`) peaks at 2,624 MiB and holds 1,664 MiB, the audio track
// alone (`open_audio`) peaks at up to 1,665 MiB (a WebM's block list) and holds 640 MiB, and a
// full open of both (a frame reader's) peaks at 3,264 MiB, the video's peak plus the audio held,
// which the rule reproduces from the per-track figures.
import type { FinError } from "@finisher/contracts";
import { finError } from "../errors.ts";

const MIB = 1 << 20;

/** Bytes a sample costs in a worker's tables, measured at 16 Mi samples a track (header note). */
export const TABLE_BYTES = {
  /** A video sample held: 1,664 MiB over 16 Mi samples. */
  videoHeld: 104,
  /** A video sample while its track is built: 2,624 MiB over 16 Mi. */
  videoPeak: 164,
  /** An audio sample held: 640 MiB over 16 Mi. */
  audioHeld: 40,
  /** An audio sample while its track is built: 1,665 MiB over 16 Mi, rounded up. */
  audioPeak: 105,
  /**
   * A presented frame copied out of a frame reader (`fin-workers` `proxy.rs` and
   * `thumbs_source.rs` clone its `SampleTable`): a 40-byte `FrameEntry` and, at most, a 16-byte
   * `SyncPoint`; built at its size, so held is its peak.
   */
  copy: 56,
} as const;

/**
 * What a job needs beside its sources' tables: the decoder's and the encoder's frames, the
 * worker's own code and buffers. Not measured (spec 6 §14's budget rows are pending): a floor
 * so that the estimate is never the tables alone. A normal source needs well under it in
 * tables (a 2 h 4K source at 60 fps about 120 MiB), so the estimate of any normal job stays
 * under every batch rule of an 8 GiB host (2 GiB, 2.8 GiB above 1080p).
 */
export const TABLE_BASE_BYTES = 512 * MIB;

/**
 * The audio samples (packets) a second of audio is counted as, per sample of its rate: the
 * stored facts name no codec, so the shortest common packet, Opus's 20 ms (960 at 48 kHz). AAC's
 * 1,024, MP3's 1,152 and AC-3's 1,536 are longer, so their counts come out a little high; a PCM
 * table in a MOV is not expanded at all (`fin-container` `demux/samples.rs`), so its count is
 * high too, which matters only at lengths no source has (93 hours at 48 kHz reach the cap).
 */
export const AUDIO_PACKET_SAMPLES = 960;

/**
 * The sources whose frame readers a render keeps open at once (`fin-workers`
 * `open_cache::MAX_OPEN`), and its export, which its verification opens (`render_verify.rs`)
 * while they may still be open. Its mix keeps an audio reader of every source it has read
 * (`mix_sources.rs`), so those are not capped.
 */
export const RENDER_FRAMES_OPEN = 8 + 1;

/** A source's sample counts as a worker's readers expand them (0: no such track). */
export interface SourceTables {
  /** The asset, when it is one: the refusal names the largest. */
  readonly asset?: string;
  readonly video: number;
  readonly audio: number;
}

/** The submitter's state a media job carries for its memory preflight (`SubmitSpec.host`). */
export interface TablesHost {
  readonly tables: ReadonlyArray<SourceTables>;
}

/** What a job opens of each source. */
export interface OpenProfile {
  /** Frame readers: each a full open of the video and the audio track (`Demuxer::open`). */
  readonly frames?: number;
  /** Audio readers: each the audio track alone (`Demuxer::open_audio`). */
  readonly audio?: number;
  /** Copies of a frame reader's presented table (`TABLE_BYTES.copy`). */
  readonly copies?: number;
  /** At most this many sources' frame readers (and copies) open at once: the largest are counted. */
  readonly framesOpen?: number;
}

/** A positive rational spelled `"n"` or `"n/d"`, as a number. */
function positive(s: unknown): number | undefined {
  if (typeof s !== "string") return undefined;
  const m = /^(\d{1,20})(?:\/(\d{1,20}))?$/.exec(s);
  if (m === null) return undefined;
  const v = Number(m[1]) / (m[2] === undefined ? 1 : Number(m[2]));
  return Number.isFinite(v) && v > 0 ? v : undefined;
}

const obj = (v: unknown): Record<string, unknown> | undefined => (typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : undefined);

const count = (v: unknown): number => (typeof v === "number" && Number.isSafeInteger(v) && v > 0 ? v : 0);

/**
 * A source's sample counts from its probe's facts, as an asset stores them and `asset.probe`
 * answers them (`duration`, `video.rate`, `audio.sampleRate`): its video samples are its
 * duration at its rate (the probe's rate is the track's samples over its duration), its audio
 * samples its duration in packets of `AUDIO_PACKET_SAMPLES`. `undefined` without a duration or
 * without a track counted: the preflight cannot tell, so it does not refuse.
 */
export function sourceTables(facts: unknown, asset?: string): SourceTables | undefined {
  const f = obj(facts);
  const duration = positive(f?.duration);
  if (duration === undefined) return undefined;
  const rate = positive(obj(f?.video)?.rate);
  const sampleRate = obj(f?.audio)?.sampleRate;
  const video = rate === undefined ? 0 : Math.ceil(duration * rate);
  const audio = typeof sampleRate === "number" && sampleRate > 0 ? Math.ceil((duration * sampleRate) / AUDIO_PACKET_SAMPLES) : 0;
  if (video === 0 && audio === 0) return undefined;
  return { ...(asset === undefined ? {} : { asset }), video, audio };
}

/**
 * A render's export as a source its verification opens: its `frames` (a video sample each) and
 * its `samples` of 48 kHz audio in packets of `AUDIO_PACKET_SAMPLES` (render facts' `range`).
 */
export function exportTables(frames: number, samples: number): SourceTables | undefined {
  const video = count(frames);
  const audio = Math.ceil(count(samples) / AUDIO_PACKET_SAMPLES);
  return video === 0 && audio === 0 ? undefined : { video, audio };
}

/** `TablesHost` of the sources counted (`undefined` when none is). */
export function tablesHost(tables: ReadonlyArray<SourceTables | undefined>): TablesHost | undefined {
  const known = tables.filter((t): t is SourceTables => t !== undefined);
  return known.length === 0 ? undefined : { tables: known };
}

/** `SubmitSpec` fields of a single-source job: its `host` when its source is counted. */
export function hostOf(tables: SourceTables | undefined): { readonly host?: TablesHost } {
  return tables === undefined ? {} : { host: { tables: [tables] } };
}

/** The sources a job's `host` names (persisted JSON: anything else is none). */
export function tablesOf(host: unknown): ReadonlyArray<SourceTables> {
  const list = obj(host)?.tables;
  if (!Array.isArray(list)) return [];
  return list.flatMap((t) => {
    const o = obj(t);
    if (o === undefined) return [];
    const asset = typeof o.asset === "string" ? { asset: o.asset } : {};
    return [{ ...asset, video: count(o.video), audio: count(o.audio) }];
  });
}

/** A table's bytes held and its build's bytes above that. */
type Track = readonly [held: number, extra: number];

const n = (k: number | undefined, t: Track): Track[] => Array.from({ length: k ?? 0 }, () => t);

/** What an audio reader of `s` (or a frame reader's audio track) holds and builds. */
const audioTrack = (s: SourceTables): Track => [s.audio * TABLE_BYTES.audioHeld, s.audio * (TABLE_BYTES.audioPeak - TABLE_BYTES.audioHeld)];

/** What `s`'s frame readers (and their copies) hold and build. */
function frameTracks(s: SourceTables, p: OpenProfile): Track[] {
  const b = TABLE_BYTES;
  const video: Track = [s.video * b.videoHeld, s.video * (b.videoPeak - b.videoHeld)];
  return [...n(p.frames, video), ...n(p.frames, audioTrack(s)), ...n(p.copies, [s.video * b.copy, 0])];
}

const heldOf = (ts: ReadonlyArray<Track>): number => ts.reduce((a, [h]) => a + h, 0);

/** The bytes a job that opens `profile` of each of `sources` needs at its worst moment. */
export function tableMemory(sources: ReadonlyArray<SourceTables>, profile: OpenProfile): number {
  const frames = sources.map((s) => frameTracks(s, profile)).sort((a, b) => heldOf(b) - heldOf(a));
  const open = [...frames.slice(0, profile.framesOpen ?? frames.length).flat(), ...sources.flatMap((s) => n(profile.audio, audioTrack(s)))];
  return TABLE_BASE_BYTES + heldOf(open) + open.reduce((m, [, x]) => Math.max(m, x), 0);
}

/** Bytes for a person: MiB under 10 GiB, else GiB to one place. */
export function memoryText(bytes: number): string {
  return bytes < 10 * 1024 * MIB ? `${Math.ceil(bytes / MIB).toLocaleString("en-US")} MiB` : `${(bytes / (1024 * MIB)).toFixed(1)} GiB`;
}

/** The refusal of a job that needs `needed` bytes where `allowed` are given. */
export function memoryRefusal(kind: string, needed: number, allowed: number, asset?: string): FinError {
  const of = asset === undefined ? "" : ` (asset ${asset} is the longest)`;
  return finError(
    "MEDIA_LIMIT",
    `this ${kind} job needs about ${memoryText(needed)} of memory for its sources' sample tables and its work${of}, and this machine allows it ${memoryText(allowed)}`,
    { limit: "memory", needed, allowed, ...(asset === undefined ? {} : { asset }) },
    "run it on a machine with more memory, or trim or split the long source into shorter files",
  );
}

/**
 * `KindSpec.memoryCheck` for a kind that opens `profile` of each source its `host` names: a
 * job whose estimate passes the bytes allowed is refused; one whose sources are not counted runs
 * (the workers' own limits stay its backstop).
 */
export function memoryCheck(kind: string, profile: OpenProfile): (job: { readonly host: unknown }, allowedBytes: number) => FinError | undefined {
  return (job, allowed) => {
    const sources = tablesOf(job.host);
    if (sources.length === 0) return undefined;
    const needed = tableMemory(sources, profile);
    if (needed <= allowed) return undefined;
    const longest = sources.reduce((a, b) => (b.video + b.audio > a.video + a.audio ? b : a));
    return memoryRefusal(kind, needed, allowed, longest.asset);
  };
}
