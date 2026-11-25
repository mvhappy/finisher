// Probing media files and committing a job's output, split from `index.js`, which re-exports
// this file; types in `probe.d.ts`.
import { call, native, sync } from "./native.js";

export function probe(path, stage) {
  return call(native.probe(path, stage ?? null));
}

export function probeBeneath(root, path, stage) {
  return call(native.probeBeneath(root, path, stage ?? null));
}

/** The BLAKE3 (hex) of a probe's staged copy; see `probe.d.ts`. */
export function stagedBlake3(stage) {
  return call(native.stagedBlake3(stage));
}

export async function commitJobOutput(from, to, maxBytes, copy, options, cancel) {
  // Options it refuses (a malformed `confineRootId`) throw before the task starts: a rejection too.
  return call(sync(() => native.commitJobOutput(from, to, maxBytes, copy ?? null, options ?? null, cancel ?? null)));
}

/** Binds a media job's inputs where they are on this server (#327); see `probe.d.ts`. */
export function materialiseMediaInputs(inputDir, request) {
  return call(native.materialiseMediaInputs(inputDir, request));
}

/** A commit's cancel flag (6E Task 13); see `probe.d.ts`. */
export const CommitCancel = native.CommitCancel;
