// Types of `media-export.js` (re-exported by `index.d.ts`): the export preflight and the
// first-party format templates (6E plan Task 8a, Decision 9).
import type { FormatTemplate, PreflightFacts, PreflightReport } from "@finisher/core-types";

/**
 * 6E Decision 9: every refusal and warning of an export over its pre-submit facts (`renderFacts`
 * with the template, the capability answer, the destination and its free space, and the layer
 * verdicts), in the order template, range, destination, originals, changed, codecs, captions,
 * layers, each refusal listing all its assets or items. Pure; writes nothing. Throws
 * `INVALID_REQUEST` for facts that do not parse.
 */
export declare function exportPreflight(facts: PreflightFacts): PreflightReport;

/** The first-party format templates, in the order `fin render --list-templates` shows them. */
export declare function templateList(): FormatTemplate[];

/**
 * The first-party template `name`, or `null`. A content pack's template (`@<pub>/<pack>:<name>`)
 * is resolved through the registry (`content.templateByRef`), never here.
 */
export declare function templateFind(name: string): FormatTemplate | null;
