function level(value: number | undefined): number {
  if (value === undefined || !Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

/** Fits a list of peaks (0..1) to `count` values, keeping the loudest peak of each bucket. */
export function resamplePeaks(peaks: readonly number[], count: number): number[] {
  const size = Math.max(0, Math.floor(count));
  const out: number[] = [];
  for (let i = 0; i < size; i += 1) {
    if (peaks.length === 0) {
      out.push(0);
      continue;
    }
    const from = Math.floor((i * peaks.length) / size);
    const to = Math.max(from + 1, Math.floor(((i + 1) * peaks.length) / size));
    let max = 0;
    for (let j = from; j < to && j < peaks.length; j += 1) max = Math.max(max, level(peaks[j]));
    out.push(max);
  }
  return out;
}

function fixed(value: number): string {
  return String(Math.round(value * 100) / 100);
}

/**
 * An SVG path for a waveform: a closed shape mirrored about the centre line,
 * one point per peak. Silence is drawn `floor` pixels tall so the strip never
 * disappears.
 */
export function waveformPath(peaks: readonly number[], width: number, height: number, floor = 1): string {
  if (peaks.length === 0 || !(width > 0) || !(height > 0)) return "";
  const mid = height / 2;
  const step = width / peaks.length;
  const points = peaks.map((peak, i) => ({ x: (i + 0.5) * step, half: Math.max(level(peak) * mid, floor / 2) }));
  const top = points.map((p) => `L${fixed(p.x)} ${fixed(mid - p.half)}`).join("");
  const bottom = [...points].reverse().map((p) => `L${fixed(p.x)} ${fixed(mid + p.half)}`).join("");
  return `M0 ${fixed(mid)}${top}L${fixed(width)} ${fixed(mid)}${bottom}Z`;
}
