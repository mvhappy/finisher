// The project file's block of `finisherd project trust` (8I Task 8; plugins-first-class §4.6): the
// file as written, the profile it names expanded (its definition is part of what the trust binds:
// `customiseHash` covers it), the plugin settings it sets, every entry that will not apply and why,
// and what it recommends (a suggestion, never an install). The trust binds the hash listed
// (`expectedCustomiseHash`); a file that does not load is said, and stays untrusted.
import type { ProjectCustomiseListing } from "@finisher/contracts";
import { safe } from "../console/safe.ts";

export const CUSTOMISE_FILE = "finisher.customise.json";

const indented = (text: string) =>
  text
    .replace(/\n$/, "")
    .split("\n")
    .map((l) => `    ${safe(l)}`)
    .join("\n");

const ignoredLine = (i: NonNullable<ProjectCustomiseListing["ignored"]>[number]) => {
  const what = i.key ?? `names.${i.kind ?? "?"}.${i.name ?? "?"}`;
  return `  ${safe(what)}${i.fromProfile === undefined ? "" : ` (from profile ${safe(i.fromProfile)})`}: ${safe(i.reason)}`;
};

/** The file's `recommend` as written (it applies only once trusted, so the listing's `suggestions` may be empty). */
function recommendsOf(text: string): string[] {
  try {
    const r = (JSON.parse(text) as { plugins?: { recommend?: unknown } }).plugins?.recommend;
    return Array.isArray(r) ? r.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** What the trust screen shows of the file, the hash to bind (absent: not bound), and the confirmation's words for it. */
export function customiseBlock(l: ProjectCustomiseListing | undefined): { readonly shown: string[]; readonly warn?: string; readonly expected?: string; readonly also: string } {
  if (l === undefined) return { shown: [], also: "" };
  if (l.status === "unreadable" || l.customiseHash === undefined) {
    return { shown: [], warn: `finisherd: ${CUSTOMISE_FILE} does not load (${safe(l.reason ?? "unreadable")}); it stays untrusted (fix it, then trust the project again)`, also: "" };
  }
  if (l.fileText === undefined) return { shown: [], expected: l.customiseHash, also: "" };
  const shown = [`${CUSTOMISE_FILE} (only its project-settable values and aliases apply, in the project layer):\n${indented(l.fileText)}`];
  const p = l.namedProfile;
  if (p !== undefined) {
    shown.push(
      p.definitionJson === undefined
        ? `It names profile ${safe(p.id)}, which is not installed here: nothing of it applies, and installing it later stops the file applying until it is trusted again.`
        : `It names profile ${safe(p.id)} (${safe(p.sha256 ?? "")}), applied in the project layer with the same limits; an update of it stops the file applying:\n${indented(p.definitionJson)}`,
    );
  }
  const settings = l.pluginSettings ?? [];
  if (settings.length > 0) shown.push(`Plugin settings it sets:\n${settings.map((s) => `  ${safe(s.key)} = ${safe(s.valueJson)}`).join("\n")}`);
  const ignored = l.ignored ?? [];
  if (ignored.length > 0) shown.push(`Not applied (a project may not set these):\n${ignored.map(ignoredLine).join("\n")}`);
  const recommend = recommendsOf(l.fileText);
  if (recommend.length > 0) shown.push(`It recommends ${recommend.map(safe).join(", ")}: suggestions only, nothing is installed or enabled.`);
  return { shown, expected: l.customiseHash, also: ` and its ${CUSTOMISE_FILE} (above, with the profile it names)` };
}
