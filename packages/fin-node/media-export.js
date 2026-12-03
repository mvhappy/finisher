// The export preflight (6E Task 8a; its template calls left with P0 Task 9: the kernel holds none) over
// crates/fin-node/src/media/render_facts.rs; the commit's checks (6E Task 13) over
// crates/fin-node/src/media/export_check.rs.
import { call, native, sync } from "./native.js";

/** The preflight's report over the facts; see `media-export.d.ts`. */
export function exportPreflight(facts) {
  return JSON.parse(sync(() => native.exportPreflight(JSON.stringify(facts))));
}

/** The size class each Lottie template of an export is checked at; see `media-export.d.ts`. */
export function exportTemplateSides(facts, template) {
  return JSON.parse(sync(() => native.exportTemplateSides(JSON.stringify(facts), JSON.stringify(template))));
}

/** The host's demux of an export against its report; see `media-export.d.ts`. */
export function checkExportOutput(path, report, maxBytes) {
  return call(native.checkExportOutput(path, JSON.stringify(report), maxBytes));
}

/** Whether a destination holds the reported file; see `media-export.d.ts`. */
export function exportFileMatches(path, bytes, blake3, cancel, options) {
  return call(native.exportFileMatches(path, bytes, blake3, cancel ?? null, options ?? null));
}

/** Whether any entry exists at a pinned destination; see `media-export.d.ts`. */
export function exportEntryExists(path, options) {
  return call(native.exportEntryExists(path, options));
}

/** Handle-relative start-up sweep of commit temporaries; see `media-export.d.ts`. */
export function sweepExportTemps(path, pid, options) {
  return call(native.sweepExportTemps(path, pid, options ?? null));
}

/** An upper bound of an export's size cap from its params; see `media-export.d.ts`. */
export function exportCommitBound(template, from, to, rate) {
  return sync(() => native.exportCommitBound(JSON.stringify(template), String(from), String(to), rate == null ? null : String(rate)));
}

/** The `factsDigest` of render facts; see `media-export.d.ts`. */
export function renderFactsDigest(facts) {
  return sync(() => native.renderFactsDigest(JSON.stringify(facts)));
}

/** Whether an export's first video encoder runs on hardware; see `media-export.d.ts`. */
export function exportVideoHardware(template, purpose, caps) {
  return sync(() => native.exportVideoHardware(JSON.stringify(template), purpose, caps == null ? null : JSON.stringify(caps)));
}

/** Whether this machine can produce a template (`null`) or why not; see `media-export.d.ts`. */
export function exportTemplateSupport(template, purpose, caps) {
  const e = sync(() => native.exportTemplateSupport(JSON.stringify(template), purpose, caps == null ? null : JSON.stringify(caps)));
  return e == null ? null : JSON.parse(e);
}
