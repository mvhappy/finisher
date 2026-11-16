// Matte assets (6D Task 17, Decision 22) over crates/fin-node/src/media/matte_job.rs.
import { call, native, sync } from "./native.js";

/** `Probe` JSON of a video file as a `matte` asset; see `media-matte.d.ts`. */
export function probeAsMatte(probe, path) {
  return sync(() => native.probeAsMatte(probe, path));
}

/** Moves a finished file into place without ever replacing one; see `media-matte.d.ts`. */
export function placeFileOnce(from, to) {
  return call(native.placeFileOnce(from, to));
}
