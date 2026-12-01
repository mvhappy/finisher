// The formats leg of the fork scenario (P0 Task 9; fc §2.4 gate 1): `@finisher/formats` copied to
// `@e2e/formats` answers every render question as the bundled pack does, so no render depends on
// who published a template pack. The fork is addressed by its qualified id; the comparison is of
// behaviour, never provenance (`fork-cases.mjs`). Over one project:
//   - `fin render --check --template <pack>:<name>` for each of the pack's four templates gives
//     the same answer or the same refusal from either pack, and a bare name still reaches the
//     bundled pack's (a registry pack never takes a bare name);
//   - where a GPU and the warmed font cache are there, `fin render --template <pack>:av1-web`
//     gives reports with the same digests (what the encoders were handed), size and codecs.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, assertEqual, fin, finRaw, log } from "./lib.mjs";
import { renderCheckDiff, renderReportDiff } from "./fork-cases.mjs";
import { installFork } from "./fork-lib.mjs";

export const BUNDLED = "@finisher/formats";
export const FORK = "@e2e/formats";
const PACK_DIR = join(ROOT, "resources", "plugins", "bundled", "formats");

/** The template names the pack contributes, in its manifest's order. */
export function packTemplateNames(dir = PACK_DIR) {
  const manifest = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8"));
  return manifest.contributes.formatTemplates.map((p) => p.replace(/^templates\//, "").replace(/\.json$/, ""));
}

/**
 * Forks the pack, installs and enables the fork, and compares what `project` (a `{dir, f}` of
 * `fork.mjs`) answers for each template by either pack. `render` is false where a render cannot
 * run here (no GPU adapter or no warmed font cache), with the reason in `skip`.
 */
export async function formatsLeg({ server, sd, work, project, render, skip }) {
  const made = await installFork({ server, work, src: PACK_DIR, from: BUNDLED, to: FORK });
  log(`fork rewrote ${made.changed.join(", ")}`);
  assertEqual((made.plan.warnings ?? []).map((w) => w.code), [], "the content fork's plan warns of nothing");
  assertEqual([made.installed.installed.kind, made.enabled.installed.state], ["content", "active"], "the formats fork installed and enabled");
  const ids = { from: BUNDLED, to: FORK };
  const check = (pack, name) => finRaw(sd, project.dir, ["render", "--check", "--template", `${pack}:${name}`]);
  for (const name of packTemplateNames()) {
    assertEqual(renderCheckDiff(check(BUNDLED, name), check(FORK, name), ids), [], `fin render --check --template ${name}: ${FORK} against ${BUNDLED}`);
  }
  // With the fork installed, a bare name is still the bundled pack's alone (fc §4.4 step 5): the
  // answer is the bundled pack's, never the fork's.
  const bare = finRaw(sd, project.dir, ["render", "--check", "--template", "av1-web"]);
  assertEqual(renderCheckDiff(bare, check(BUNDLED, "av1-web"), { from: FORK, to: BUNDLED }), [], "a bare template name with the fork installed answers as the bundled pack's");
  if (!render) {
    log(skip);
    return;
  }
  const rendered = (pack) => fin(sd, project.dir, ["render", "--template", `${pack}:av1-web`, "--out", `formats-${pack.slice(1).replace("/", "-")}.mp4`, "--json"]);
  assertEqual(renderReportDiff(rendered(BUNDLED), rendered(FORK), ids), [], `fin render --template av1-web: ${FORK} against ${BUNDLED}`);
}
