// A look's `in/template-checks.json` (`media.look` and `media.previewFrames`' `prepare`): the
// passes it may draw with, and the listing the job's size questions trust (`template-size-wait.ts`).
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { RenderManifest, TemplateChecked, TemplateChecks as TemplateChecksFile } from "@finisher/core-types";
import { readBinding } from "../jobs/materialiser.ts";
import type { TemplateChecks } from "./template-check.ts";
import type { LookTemplateListing } from "./template-size-wait.ts";

/**
 * A look's `in/template-checks.json` (`prepare`, after the manifest is written into `inDir`): the
 * passing verdicts of the manifest's template assets. Each one without a pass gets a check
 * started from its original (`ensure`); its layer is skipped `TEMPLATE_UNCHECKED {noVerdict}` this
 * time. A listed pass whose bytes the file no longer has is skipped `{otherBytes}` by the worker,
 * not retried: no check starts until the asset's fingerprint changes. Without `checks` the list is empty and no template is loaded.
 */
export async function writeLookTemplateChecks(
  inDir: string,
  checks: Pick<TemplateChecks, "passing" | "ensure"> | undefined,
  onListed?: (listing: LookTemplateListing) => void,
): Promise<void> {
  const listed: TemplateChecked[] = [];
  const originals = new Map<string, string>();
  if (checks !== undefined) {
    const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
    // The manifest names each original; the binding places it (#327).
    const bound = await readBinding(inDir);
    const seen = new Set<string>();
    for (const a of manifest.assets) {
      if (a.kind !== "lottieTemplate" || seen.has(a.fingerprint)) continue;
      seen.add(a.fingerprint);
      const pass = await checks.passing(a.fingerprint);
      const original = bound.file(a.input);
      if (pass !== undefined) {
        listed.push(pass);
        if (original !== undefined) originals.set(a.fingerprint, original.path);
      } else if (original !== undefined) void checks.ensure(a.fingerprint, original.path);
    }
  }
  // What the job's size questions trust (`template-size-wait.ts`), never the job directory.
  onListed?.({ checks: listed, originals });
  const file: TemplateChecksFile = { version: 1, checks: listed };
  await writeFile(join(inDir, "template-checks.json"), JSON.stringify(file), { mode: 0o600 });
}
