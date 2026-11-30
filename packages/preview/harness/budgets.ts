// The latency and budget rows' Node side (6F Task 22; Decisions 15, 26): the measured rows, the
// two kinds of bound each one has, the gate, the JSON record, and the flash/beep project the
// rows play. Every run records every row (Decision 26: measurements are JSON test output, never
// `preview.stats`). A row's **CI bound** is loose (headless rAF on a loaded host is noisy) and
// always gates; its **§14 bound** gates only on hosts that ask (`FIN_STRICT_TIMING=1`), against
// spec §14's D31-minimum column (every supported machine meets it; the reference column is
// recorded beside it as the target). A row with nothing to measure yet records why, and never
// fails, unless the host can measure it (`required`): then no value fails every run. Test tooling, never shipped.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import type { TestInfo } from "@playwright/test";
import type { RunningHarness } from "./fixtures.ts";
import { beepPlane, type FlashBeep, flashBeep, solidPng, wav16 } from "./flash-beep.ts";

export interface Row {
  name: string;
  unit: string;
  /** The measured value; `null` when there is nothing to measure here (`note` says why). */
  value: number | null;
  /** Gates every run. */
  ci?: number;
  /** Spec §14's D31-minimum bound: gates under `FIN_STRICT_TIMING=1` only. */
  strict?: number;
  /** Spec §14's reference-machine bound, recorded as the target. */
  reference?: number;
  note?: string;
  /** The host can measure it: no value (`null`) is a failure on every run, not "not measured". */
  required?: boolean;
}

/** What the §14 bound says of a row: `not measured` when it has one but no value (never a failure). */
export type StrictStatus = "pass" | "fail" | "not measured" | "no bound";

export interface Verdict {
  strict: boolean;
  failures: string[];
  rows: Array<Row & { ciPass: boolean | null; strictPass: boolean | null; strictStatus: StrictStatus }>;
}

/** Whether this run gates the §14 numbers: hosts set `FIN_STRICT_TIMING=1`; CI never does. */
export function strictTiming(env: Record<string, string | undefined> = process.env): boolean {
  return env.FIN_STRICT_TIMING === "1";
}

/** Each row against its bounds (upper bounds: a value at the bound passes). */
export function judge(rows: readonly Row[], strict: boolean): Verdict {
  const failures: string[] = [];
  const out = rows.map((r) => {
    const ciPass = r.value === null || r.ci === undefined ? null : r.value <= r.ci;
    const strictPass = r.value === null || r.strict === undefined ? null : r.value <= r.strict;
    if (ciPass === false) failures.push(`${r.name}: ${r.value} ${r.unit} > CI bound ${r.ci} ${r.unit}`);
    if (r.value === null && r.required === true) failures.push(`${r.name}: no value, though this host can measure it (${r.note ?? "no note"})`);
    if (strict && strictPass === false) failures.push(`${r.name}: ${r.value} ${r.unit} > §14 bound ${r.strict} ${r.unit} (FIN_STRICT_TIMING=1)`);
    const strictStatus: StrictStatus = r.strict === undefined ? "no bound" : r.value === null ? (r.required === true ? "fail" : "not measured") : strictPass ? "pass" : "fail";
    return { ...r, ciPass, strictPass, strictStatus };
  });
  return { strict, failures, rows: out };
}

/** Records `rows` (and `extra`) as the test's JSON output and judges them; the spec asserts `failures` empty. */
export function record(info: TestInfo, name: string, rows: readonly Row[], extra: Record<string, unknown> = {}): Verdict {
  const v = judge(rows, strictTiming());
  const body = JSON.stringify({ ...extra, test: info.title, project: info.project.name, strict: v.strict, rows: v.rows }, null, 2);
  const path = info.outputPath(`${name}.json`);
  writeFileSync(path, body);
  info.annotations.push({ type: name, description: JSON.stringify({ strict: v.strict, rows: v.rows }) });
  void info.attach(name, { body, contentType: "application/json" });
  console.log(`${info.title} [${info.project.name}]${v.strict ? " (FIN_STRICT_TIMING=1)" : ""}`);
  console.table(v.rows.map((r) => ({ row: r.name, value: r.value === null ? (r.note ?? "n/a") : `${r.value} ${r.unit}`, ci: r.ci ?? "", "§14": r.strict === undefined ? "" : v.strict ? `${r.strict} (${r.strictStatus})` : r.strict, ref: r.reference ?? "" })));
  return v;
}

/** The `p`-quantile (0–1) of `xs` by the nearest rank; NaN when empty. */
export function quantile(xs: readonly number[], p: number): number {
  if (xs.length === 0) return Number.NaN;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.max(0, Math.ceil(p * s.length) - 1))]!;
}

export const round = (x: number, digits = 2): number => +x.toFixed(digits);

/** rAF timestamps → the missed ones: a delta past 1.5× the median delta (the scheduler's rule) counts the frames it skipped. */
export function rafDrops(ts: readonly number[]): { rafs: number; medianMs: number; missed: number; fraction: number } {
  const d = ts.slice(1).map((t, i) => t - ts[i]!).filter((x) => x > 0);
  const medianMs = quantile(d, 0.5);
  const missed = d.reduce((n, x) => n + (x > 1.5 * medianMs ? Math.round(x / medianMs) - 1 : 0), 0);
  return { rafs: ts.length, medianMs, missed, fraction: missed / Math.max(1, d.length + missed) };
}

export interface FlashBeepProject {
  projectId: string;
  timeline: string;
  tl: FlashBeep;
}

interface Snapshot {
  rev: number;
  generation: unknown;
  project: { schemaVersion: number; timelines: Array<{ id: string }> };
}

/** The asset ops for a file already in the project's folder (`asset.probe` → `asset.add`). */
async function assetAdd(h: RunningHarness, projectId: string, path: string, id: string): Promise<Record<string, unknown>> {
  const probe = await h.call<Record<string, unknown>>("asset.probe", { projectId, path });
  const op: Record<string, unknown> = { op: "asset.add", id, kind: probe.kind, location: probe.location, fingerprint: probe.fingerprint };
  for (const k of ["contentHash", "duration", "audio", "image"] as const) if (probe[k] !== undefined) op[k] = probe[k];
  return op;
}

/**
 * A project of the run's own playing `flashBeep(o)`: a white PNG on a video track for each flash
 * (`flashFrames` long; black between, the empty frame), the beeps' WAV on an audio track from 0;
 * its `pcm48` made before playing.
 */
export async function flashBeepProject(h: RunningHarness, o: Parameters<typeof flashBeep>[0] = {}): Promise<FlashBeepProject> {
  const tl = flashBeep(o);
  const { projectId } = await h.call<{ projectId: string }>("project.create", { name: "Flash beep", rate: tl.fps });
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const dir = projects.find((p) => p.projectId === projectId)?.dir;
  if (dir === undefined) throw new Error(`project.list has no folder for ${projectId}`);
  writeFileSync(join(dir, "flash.png"), solidPng(160, 90, [255, 255, 255]));
  writeFileSync(join(dir, "beeps.wav"), wav16(beepPlane(tl)));
  const snap = await h.call<Snapshot>("snapshot.get", { projectId, branch: "main" });
  const timeline = snap.project.timelines[0]!.id;
  const ops: Record<string, unknown>[] = [
    await assetAdd(h, projectId, join(dir, "flash.png"), "$png"),
    await assetAdd(h, projectId, join(dir, "beeps.wav"), "$wav"),
    { op: "track.add", id: "$v", timeline, kind: "video" },
    { op: "track.add", id: "$a", timeline, kind: "audio" },
    { op: "item.insert", id: "$beeps", track: "$a", at: "0", duration: tl.end, mode: "overwrite", kind: "clip", asset: "$wav", sourceIn: "0" },
    ...tl.events.map((e, i) => ({ op: "item.insert", id: `$f${i}`, track: "$v", at: e.time, duration: tl.flashDuration, mode: "overwrite", kind: "image", asset: "$png" })),
  ];
  const tx = { txId: crypto.randomUUID(), author: "harness-fixture", branch: "main", baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops };
  const committed = await h.call<{ bindings: Record<string, string> }>("tx.commit", { projectId, tx, generation: snap.generation });
  const pcm = await h.call<{ state: string }>("media.pcm", { projectId, asset: committed.bindings.$wav! });
  if (pcm.state !== "ready") throw new Error(`media.pcm answered ${JSON.stringify(pcm)}`);
  return { projectId, timeline, tl };
}
