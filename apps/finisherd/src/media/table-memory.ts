// The memory preflight of the media kinds (#224, the owner's decision of 2026-11-26): a worker
// reads up to 16 Mi samples a track, and a source near that costs its readers several GiB of
// sample tables, more than a media job's memory rule gives it on a smaller host (a share of the
// RAM, `media/memory.ts`). Such a job is refused before it runs, with what it needs and what it
// is allowed, instead of ending late as a memory failure the engine retries.
//
// The estimate (`tableMemory`): each source's sample counts, from what its probe stored on the
// asset (`sourceTables`), times what a sample costs in the readers the job opens of it, plus a
// fixed base. Readers open one after another (a source's frame reader, then its audio reader;
// `fin-container` builds a file's audio track, then its video track), so what is open at the
// worst moment is counted as every table held plus the largest one's build above its held size.
// The bytes are measured, in release, at 16 Mi samples a track (`fin-probe`
// `tests/worker_memory.rs`, which prints them; spec 6 §6.1's MEDIAIO-2 note, beside
// `fin_probe::WORKER_HEAP_PEAK`): the video track alone (`Demuxer::open_video`) peaks at 2,624
// MiB and holds 1,664 MiB, the audio track alone (`open_audio`) peaks at up to 1,665 MiB (a
// WebM's block list) and holds 640 MiB. A full open of both (a frame reader's) peaked at 3,264
// MiB, the video's peak plus the audio held; the per-track figures put it at 3,344 MiB, a little
// above (the audio's build, the larger one above its held size, is counted instead of the
// video's).
import type { FinError } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { MemoryAllowance } from "../jobs/kinds.ts";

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
 * worker's own code and buffers. **Not measured** (spec 6 §14's budget rows are pending): a low
 * guess, so that the estimate is never the tables alone. The estimate as a whole is a model,
 * not a bound: the tables are counted from measured costs, the readers from the workers' code,
 * the base guessed low, so it can come out above or below what the worker uses. It refuses a job
 * only when the modelled need passes the allowance; a job it accepts can still meet the workers'
 * own limits, the backstop. A normal source needs little in tables (a 2 h 4K source at 60 fps
 * well under 200 MiB), so the estimate of a normal job stays under every batch rule of an 8 GiB
 * host (2 GiB, 2.8 GiB above 1080p).
 */
export const TABLE_BASE_BYTES = 512 * MIB;

/**
 * What a decoder of a mix's pool holds beside its asset's audio table or tables (#788,
 * `fin-workers` `mix_sources.rs`; `SourceTables.shared`): its codec state, its resamplers and the
 * decoded frames it keeps (about a block's). Measured on Linux only, with a counting allocator,
 * four decoders sharing one table, each read 20 s forward in 1 s blocks: 0.8 MiB held and 0.9
 * MiB at peak a decoder for 48 kHz stereo AAC (symphonia), 0.4 to 0.5 MiB for mono AAC and Opus.
 * Counted at about twice that, for more channels and higher rates (the frames a decoder keeps
 * grow with both). Not seen by that count, so not measured: what a decoder allocates outside the
 * Rust allocator, libopus's state on every platform and AudioToolbox's (macOS) or Media
 * Foundation's (Windows) AAC decoder.
 */
export const AUDIO_DECODER_BYTES = 2 * MIB;

/**
 * The decoded frames a worker's open sources keep together (`fin-workers`
 * `open_cache::FRAME_BUDGET`, 1 GiB): added to the base of the kinds that read sources through
 * it (a render, a look, a preview frame).
 */
export const FRAME_BUDGET_BYTES = 1024 * MIB;

/**
 * The audio samples (packets) a second of audio is counted as, per sample of its rate: the
 * stored facts name no codec, so the common case, AAC's 1,024. Not a bound: Opus's 20 ms (960 at
 * 48 kHz) counts about 7 % low and its shorter packets far lower, as do AMR's and Vorbis's short
 * ones; MP3's 1,152 and AC-3's 1,536 count high. A PCM table in a MOV is not expanded at all
 * (`fin-container` `demux/samples.rs`), so its count is high, which matters only at lengths no
 * source has. The facts give the movie's duration, not the audio track's own: an edit list that
 * presents a little of a long track counts it low (the workers' limits stay its backstop).
 */
export const AUDIO_PACKET_SAMPLES = 1024;

/**
 * The sources whose frame readers a render keeps open at once (`fin-workers`
 * `open_cache::MAX_OPEN`), and its export, which its verification opens (`render_verify.rs`)
 * while they may still be open.
 */
export const RENDER_FRAMES_OPEN = 8 + 1;

/** The sources a look's or a preview frame's worker keeps open at once (`open_cache::MAX_OPEN`). */
export const LOOK_FRAMES_OPEN = 8;

/** A source's sample counts as a worker's readers expand them (0: no such track). */
export interface SourceTables {
  /** The asset, when it is one: the refusal names the largest. */
  readonly asset?: string;
  readonly video: number;
  readonly audio: number;
  /** Its frame readers, when its submitter knows them (else the kind's `OpenProfile`). */
  readonly frames?: number;
  /** Copies of its frame reader's table, when known (else the kind's). */
  readonly copies?: number;
  /**
   * Its audio readers, when known (else the kind's): a mix's pools (`media/audio-readers.ts`) or
   * an export's one reader, `AUDIO_DECODER_BYTES` each beside the tables (see `shared`).
   */
  readonly readers?: number;
  /**
   * Its counted readers share one table (#788): an MP4/MOV original, which `fin-codecs` reads
   * through `fin-container` (`AudioShare`). Any other container is reopened by each decoder,
   * which parses its own table (symphonia's CAF reader keeps 32 B a packet), so each counts one.
   */
  readonly shared?: boolean;
  /** A render's export, which its verification reads after the mix (`OpenProfile.phases`). */
  readonly export?: boolean;
}

/** The submitter's state a media job carries for its memory preflight (`SubmitSpec.host`). */
export interface TablesHost {
  readonly tables: ReadonlyArray<SourceTables>;
}

/** What a job opens of each source, unless the source says otherwise. */
export interface OpenProfile {
  /** Frame readers: each a full open of the video and the audio track (`Demuxer::open`). */
  readonly frames?: number;
  /** Audio readers: each the audio track alone (`Demuxer::open_audio`). */
  readonly audio?: number;
  /** Copies of a frame reader's presented table (`TABLE_BYTES.copy`). */
  readonly copies?: number;
  /** At most this many sources' frame readers (and copies) open at once: the largest are counted. */
  readonly framesOpen?: number;
  /** It reads sources through the open cache: its frames (`FRAME_BUDGET_BYTES`) go on the base. */
  readonly frameBudget?: boolean;
  /**
   * A render's two phases, which never overlap (`render.rs`): the audio mixed first, its pools
   * dropped when the mix returns, then the frames through the open cache and the export's
   * verification. Its need is the larger phase's: the sources' audio readers in the first; the
   * frame readers, the frame budget and the export's readers in the second.
   */
  readonly phases?: boolean;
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
  const shared = isobmff(obj(f?.location)?.path) ? { shared: true } : {};
  return { ...(asset === undefined ? {} : { asset }), video, audio, ...shared };
}

/** The file names of the MP4/MOV family, whose audio readers share a table (`SourceTables.shared`). */
const ISOBMFF = /\.(mp4|m4a|m4v|m4b|mov|qt|3gp|3g2)$/i;

/**
 * Whether `path` names an MP4/MOV file. The stored facts name no container, so the file name
 * stands in for it: a file whose name says otherwise is counted a table per decoder (high), and
 * one named `.mp4` that `fin-codecs` reads as another container would count low.
 */
const isobmff = (path: unknown): boolean => typeof path === "string" && ISOBMFF.test(path);

/**
 * A render's export as a source its verification opens (a frame reader, an audio reader): its
 * `frames` (a video sample each) and its `samples` of 48 kHz audio in packets of
 * `AUDIO_PACKET_SAMPLES` (render facts' `range`).
 */
export function exportTables(frames: number, samples: number): SourceTables | undefined {
  const video = count(frames);
  const audio = Math.ceil(count(samples) / AUDIO_PACKET_SAMPLES);
  return video === 0 && audio === 0 ? undefined : { video, audio, frames: 1, readers: 1, export: true };
}

/** `TablesHost` of the sources counted (`undefined` when none is). */
export function tablesHost(tables: ReadonlyArray<SourceTables | undefined>): TablesHost | undefined {
  const known = tables.filter((t): t is SourceTables => t !== undefined);
  return known.length === 0 ? undefined : { tables: known };
}

/** `t` with its audio readers counted by its mix's pools (`media/audio-readers.ts`). */
export function withReaders(t: SourceTables | undefined, readers: number): SourceTables | undefined {
  return t === undefined ? undefined : { ...t, readers };
}

/** `SubmitSpec` fields of a single-source job: its `host` when its source is counted. */
export function hostOf(tables: SourceTables | undefined): { readonly host?: TablesHost } {
  return tables === undefined ? {} : { host: { tables: [tables] } };
}

/** The sources `state` names (a job's `host` or `extra`, persisted JSON: anything else is none). */
export function tablesOf(state: unknown): ReadonlyArray<SourceTables> {
  const list = obj(state)?.tables;
  if (!Array.isArray(list)) return [];
  return list.flatMap((t) => {
    const o = obj(t);
    if (o === undefined) return [];
    const opt = (k: "frames" | "copies" | "readers") => (typeof o[k] === "number" && Number.isSafeInteger(o[k]) && (o[k] as number) >= 0 ? { [k]: o[k] as number } : {});
    const asset = typeof o.asset === "string" ? { asset: o.asset } : {};
    const exported = o.export === true ? { export: true } : {};
    const shared = o.shared === true ? { shared: true } : {};
    return [{ ...asset, video: count(o.video), audio: count(o.audio), ...opt("frames"), ...opt("copies"), ...opt("readers"), ...shared, ...exported }];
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
  // A source with no picture (audio alone) has no frame reader.
  const frames = s.video === 0 ? 0 : (s.frames ?? p.frames);
  return [...n(frames, video), ...n(frames, audioTrack(s)), ...n(s.copies ?? p.copies, [s.video * b.copy, 0])];
}

const heldOf = (ts: ReadonlyArray<Track>): number => ts.reduce((a, [h]) => a + h, 0);

/** Tables open together: all held, and the largest one's build above that. */
const together = (open: ReadonlyArray<Track>): number => heldOf(open) + open.reduce((m, [, x]) => Math.max(m, x), 0);

/** The bytes a job that opens `profile` of each of `sources` needs at its worst moment. */
export function tableMemory(sources: ReadonlyArray<SourceTables>, profile: OpenProfile): number {
  const frames = sources.map((s) => frameTracks(s, profile)).sort((a, b) => heldOf(b) - heldOf(a));
  const framesOpen = frames.slice(0, profile.framesOpen ?? frames.length).flat();
  // A kind's readers each parse their own table; a source's counted readers share one when it is
  // an MP4/MOV (#788), else each has its own; each counted reader has its decoder's state too.
  const audioOf = (s: SourceTables): Track[] => {
    if (s.readers === undefined) return n(profile.audio, audioTrack(s));
    if (s.readers === 0) return [];
    const [held, extra] = audioTrack(s);
    return s.shared === true ? [audioTrack(s), ...n(s.readers, [AUDIO_DECODER_BYTES, 0])] : n(s.readers, [held + AUDIO_DECODER_BYTES, extra]);
  };
  const budget = profile.frameBudget === true ? FRAME_BUDGET_BYTES : 0;
  if (profile.phases !== true) return TABLE_BASE_BYTES + budget + together([...framesOpen, ...sources.flatMap(audioOf)]);
  const mix = together(sources.filter((s) => s.export !== true).flatMap(audioOf));
  const pictures = budget + together([...framesOpen, ...sources.filter((s) => s.export === true).flatMap(audioOf)]);
  return TABLE_BASE_BYTES + Math.max(mix, pictures);
}

/** Bytes for a person: MiB under 10 GiB, else GiB to one place. */
export function memoryText(bytes: number): string {
  return bytes < 10 * 1024 * MIB ? `${Math.ceil(bytes / MIB).toLocaleString("en-US")} MiB` : `${(bytes / (1024 * MIB)).toFixed(1)} GiB`;
}

/**
 * The refusal of a job that needs `needed` bytes where `allowed` are given. Where the RAM's
 * share bound them, a machine with more memory runs it; where the rule's cap did, no machine
 * does, so only shorter sources (or fewer long ones at once) help.
 */
export function tablesRefusal(kind: string, needed: number, allowed: MemoryAllowance, sources: number, asset?: string): FinError {
  const of = asset === undefined ? "" : ` (asset ${asset} is the longest)`;
  const fewer = sources > 1 ? ", or use fewer long sources at once" : "";
  const [where, fix] = allowed.ramBound
    ? [`this machine allows it ${memoryText(allowed.bytes)}`, `run it on a machine with more memory, or trim or split the long source into shorter files${fewer}`]
    : [`a ${kind} job may use at most ${memoryText(allowed.bytes)} on any machine`, `trim or split the long source into shorter files${fewer}`];
  return finError(
    "MEDIA_LIMIT",
    `this ${kind} job needs about ${memoryText(needed)} of memory for its sources' sample tables and its work${of}, and ${where}`,
    { limit: "memory", needed, allowed: allowed.bytes, ...(asset === undefined ? {} : { asset }) },
    fix,
  );
}

/**
 * `KindSpec.memoryCheck` for a kind that opens `profile` of each source its `host` (at
 * dispatch) and its `prepare`'s `extra` (after it) name: a job whose estimate passes the bytes
 * allowed is refused; one whose sources are not counted runs (the workers' own limits stay its
 * backstop).
 */
export function memoryCheck(kind: string, profile: OpenProfile): (job: { readonly host: unknown; readonly extra?: unknown }, allowed: MemoryAllowance) => FinError | undefined {
  return (job, allowed) => {
    const sources = [...tablesOf(job.host), ...tablesOf(job.extra)];
    if (sources.length === 0) return undefined;
    const needed = tableMemory(sources, profile);
    if (needed <= allowed.bytes) return undefined;
    const longest = sources.reduce((a, b) => (b.video + b.audio > a.video + a.audio ? b : a));
    return tablesRefusal(kind, needed, allowed, sources.length, longest.asset);
  };
}
