// The subtitle formats of `@example/ts-tools`' file commands (plan 8L Task 9): an SRT reader
// and a WebVTT writer, plus the two conversions between cues and the project's caption items.
// Pure functions that use no SDK code and make no host calls (`plugin.ts` answers a
// `SubtitleError` as the plugin's error), so the SDK's unit tests run them as they are.
import type { Op, Project } from "@finisher/core-types";

/** A file or project these formats cannot take: `code` and `details` as the plugin's error. */
export class SubtitleError extends Error {
  readonly code: string;
  readonly details: Readonly<Record<string, unknown>>;
  constructor(code: string, message: string, details: Readonly<Record<string, unknown>> = {}) {
    super(message);
    this.code = code;
    this.details = details;
  }
}

/** One subtitle: when it shows and what it says (one line, whitespace collapsed). */
export interface Cue {
  readonly startMs: number;
  readonly endMs: number;
  readonly text: string;
}

// Minutes and seconds `[0-5]\d`, milliseconds at most three digits: `00:60:00,000` is no time.
const TIMING = /^(\d{1,2}):([0-5]\d):([0-5]\d)[,.](\d{1,3})\s*-->\s*(\d{1,2}):([0-5]\d):([0-5]\d)[,.](\d{1,3})(?:\s.*)?$/;

const ms = (h: string, m: string, s: string, f: string): number => ((Number(h) * 60 + Number(m)) * 60 + Number(s)) * 1000 + Number(f.padEnd(3, "0"));

/** SRT's formatting: `<i>`, `<b>`, `<u>`, `<font …>` (and their ends), `{\an8}`-style overrides. Any other text is literal. */
const FORMATTING = /<\/?(?:i|b|u|font)(?:\s[^>]*)?>|\{\\[^}]*\}/gi;

/** The cues of an SRT file; `SRT_INVALID {block}` (1-based) names the first block that is no cue. */
export function parseSrt(text: string): Cue[] {
  const blocks = text.replace(/^﻿/, "").replace(/\r\n?/g, "\n").trim().split(/\n{2,}/);
  const cues: Cue[] = [];
  blocks.forEach((block, i) => {
    if (block.trim() === "") return;
    const lines = block.split("\n");
    // An index line is optional; the timing line is not.
    const at = /^\d+$/.test(lines[0]?.trim() ?? "") ? 1 : 0;
    const m = TIMING.exec(lines[at]?.trim() ?? "");
    if (m === null) throw new SubtitleError("SRT_INVALID", `block ${i + 1} has no timing line`, { block: i + 1 });
    const startMs = ms(m[1]!, m[2]!, m[3]!, m[4]!);
    const endMs = ms(m[5]!, m[6]!, m[7]!, m[8]!);
    if (endMs <= startMs) throw new SubtitleError("SRT_INVALID", `block ${i + 1} ends before it starts`, { block: i + 1 });
    const body = lines
      .slice(at + 1)
      .join(" ")
      .replace(FORMATTING, "")
      .replace(/\s+/g, " ")
      .trim();
    if (body !== "") cues.push({ startMs, endMs, text: body });
  });
  return cues;
}

const pad = (n: number, width: number): string => String(n).padStart(width, "0");

/** `HH:MM:SS.mmm`, the WebVTT form. */
export function vttTime(t: number): string {
  return `${pad(Math.floor(t / 3_600_000), 2)}:${pad(Math.floor(t / 60_000) % 60, 2)}:${pad(Math.floor(t / 1000) % 60, 2)}.${pad(t % 1000, 3)}`;
}

/** `text` as WebVTT cue text: `&`, `<` and `>` escaped, so it reads back as written (never as markup). */
const vttText = (text: string): string => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

/** A WebVTT file of `cues`, in order. */
export function renderVtt(cues: readonly Cue[]): string {
  return `WEBVTT\n\n${cues.map((c) => `${vttTime(c.startMs)} --> ${vttTime(c.endMs)}\n${vttText(c.text)}\n`).join("\n")}`;
}

const gcd = (a: number, b: number): number => (b === 0 ? Math.abs(a) : gcd(b, a % b));

/** A rational in the model's canonical text: lowest terms, `n` or `n/d`. */
export function rat(n: number, d: number): string {
  const g = gcd(n, d) || 1;
  const [p, q] = [n / g, d / g];
  return q === 1 ? String(p) : `${p}/${q}`;
}

/** `"n"` or `"n/d"` as `[n, d]`. */
function parseRat(s: string): [number, number] {
  const [n, d] = s.split("/");
  return [Number(n), d === undefined ? 1 : Number(d)];
}

/** The cues of the main timeline's caption tracks, in time order (a caption's words joined by a space). */
export function cuesOf(project: Project): Cue[] {
  const main = project.timelines[0];
  if (main === undefined) return [];
  const cues: Cue[] = [];
  for (const track of main.tracks) {
    if (track.kind !== "caption") continue;
    for (const item of track.items) {
      if (item.kind !== "caption") continue;
      const [sn, sd] = parseRat(item.start);
      const [dn, dd] = parseRat(item.duration);
      const startMs = Math.round((sn * 1000) / sd);
      cues.push({ startMs, endMs: startMs + Math.round((dn * 1000) / dd), text: item.words.map((w) => w.text).join(" ") });
    }
  }
  return cues.sort((a, b) => a.startMs - b.startMs || a.endMs - b.endMs);
}

/**
 * The transaction that places `cues` as caption items on the main timeline: on its first
 * unlocked caption track, or on one added for them. Times are snapped to the timeline's frames
 * (a cue never starts before the one before it ends, and lasts a frame at least); a cue's words
 * share its duration evenly.
 */
export function captionOps(project: Project, cues: readonly Cue[], style: string): Op[] {
  const main = project.timelines[0];
  if (main === undefined) throw new SubtitleError("NO_TIMELINE", "the project has no timeline");
  const [rn, rd] = parseRat(main.rate);
  const frames = (t: number): number => Math.round((t * rn) / (1000 * rd));
  const ops: Op[] = [];
  let track = main.tracks.find((t) => t.kind === "caption" && t.lock !== true)?.id;
  if (track === undefined) {
    ops.push({ op: "track.add", id: "$caps", timeline: main.id, kind: "caption" });
    track = "$caps";
  }
  let next = 0;
  cues.forEach((cue, i) => {
    const start = Math.max(frames(cue.startMs), next);
    const length = Math.max(frames(cue.endMs) - start, 1);
    next = start + length;
    const words = cue.text.split(" ");
    ops.push({
      op: "item.insert",
      id: `$cue${i}`,
      track,
      at: rat(start * rd, rn),
      duration: rat(length * rd, rn),
      mode: "overwrite",
      kind: "caption",
      style,
      words: words.map((text, w) => ({ text, start: rat(w * length * rd, words.length * rn), end: rat((w + 1) * length * rd, words.length * rn) })),
    });
  });
  return ops;
}
