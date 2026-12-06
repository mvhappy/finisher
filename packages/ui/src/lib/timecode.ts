/** Formats a frame count as non-drop-frame timecode, `HH:MM:SS:FF`. */
export function framesToTimecode(frames: number, fps = 24): string {
  if (!Number.isFinite(frames) || !Number.isInteger(fps) || fps <= 0) return "00:00:00:00";
  const total = Math.max(0, Math.floor(frames));
  const ff = total % fps;
  const seconds = Math.floor(total / fps);
  const ss = seconds % 60;
  const mm = Math.floor(seconds / 60) % 60;
  const hh = Math.floor(seconds / 3600);
  return [hh, mm, ss, ff].map((n) => String(n).padStart(2, "0")).join(":");
}

/** Formats seconds as timecode at the given frame rate. */
export function secondsToTimecode(seconds: number, fps = 24): string {
  return framesToTimecode(Math.round(seconds * fps), fps);
}

/** Formats seconds as a short duration, `M:SS` or `H:MM:SS`. */
export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds)) return "0:00";
  const total = Math.max(0, Math.round(seconds));
  const s = total % 60;
  const m = Math.floor(total / 60) % 60;
  const h = Math.floor(total / 3600);
  const tail = `${String(s).padStart(2, "0")}`;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${tail}` : `${m}:${tail}`;
}

/**
 * Formats a clip length compactly: `S:FF`, `M:SS:FF` or `H:MM:SS:FF`, leaving
 * out the leading units that are zero.
 */
export function framesToShortTimecode(frames: number, fps = 24): string {
  const [hh = "00", mm = "00", ss = "00", ff = "00"] = framesToTimecode(frames, fps).split(":");
  if (hh !== "00") return `${Number(hh)}:${mm}:${ss}:${ff}`;
  if (mm !== "00") return `${Number(mm)}:${ss}:${ff}`;
  return `${Number(ss)}:${ff}`;
}
