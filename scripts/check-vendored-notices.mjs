// Vendored notices (6F Task 17 review B3). `@finisher/preview`'s `dist/` ships dotlottie-web as
// installed (`scripts/build-preview.mjs` copies its `index.js` and wasm into
// `dist/vendor/dotlottie-web/`, with THIRD_PARTY_NOTICES.md's dotlottie-web section as
// `NOTICES.md`), and no other gate sees an npm package's bundled code (check-notices walks the Cargo
// graph). So: every component `third_party/preview-tools.json` `dotlottieWeb.bundledComponents`
// lists (each `{name, version?, licence, takenUnder, text?}`) must be
// - named in backticks in the notices' dotlottie-web section, with its version when one is listed;
// - given its licence text: a heading `### dotlottie-web: <text>` in that section, or, when it is
//   taken under Apache-2.0, the Apache License 2.0's text somewhere in the notices (carried once).
// Each breach is NOTICE_VENDORED.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

const NOTICES = "THIRD_PARTY_NOTICES.md";
const TOOLS = "third_party/preview-tools.json";
const SECTION = "## dotlottie-web";
const THORVG = "## thorvg";

/**
 * THIRD_PARTY_NOTICES.md's dotlottie-web section: its heading to the next top-level `## ` heading
 * outside a fenced block (a licence text may hold `## ` lines of its own); absent: "".
 */
export function dotlottieSection(notices) {
  return sectionOf(notices, SECTION);
}

/** The top-level section of `notices` whose heading starts with `heading` (fences skipped; absent: ""). */
export function sectionOf(notices, heading) {
  const all = notices.split("\n");
  const start = all.findIndex((l) => l.startsWith(heading));
  if (start < 0) return "";
  const lines = all.slice(start);
  let fenced = false;
  const end = lines.findIndex((l, i) => {
    if (l.startsWith("```")) fenced = !fenced;
    return i > 0 && !fenced && l.startsWith("## ");
  });
  return lines.slice(0, end < 0 ? lines.length : end).join("\n");
}

/** The Apache License 2.0's text as the notices carry it once (vo-aacenc's `COPYING`), fenced; absent: "". */
export function apacheText(notices) {
  const m = notices.match(/^### [^\n]*Apache License 2\.0[^\n]*\n```text\n[\s\S]*?\n```$/m);
  return m === null ? "" : m[0];
}

/**
 * The `NOTICES.md` shipped beside the vendored dotlottie-web: its section, thorvg's (whose texts
 * its thorvg shares) and the Apache License 2.0's text (what the Apache-taken components need), so
 * the file stands alone. "" when a part is missing.
 */
export function vendoredNotices(notices) {
  const parts = [dotlottieSection(notices), sectionOf(notices, THORVG), apacheText(notices)];
  return parts.every((p) => p !== "") ? `${parts.map((p) => p.trimEnd()).join("\n\n")}\n` : "";
}

/** Violation lines for `tools` (preview-tools.json, parsed) against the `notices` text. */
export function check({ tools, notices }) {
  const out = [];
  const fail = (m) => out.push(`NOTICE_VENDORED: ${m}`);
  const components = tools?.dotlottieWeb?.bundledComponents;
  if (!Array.isArray(components) || components.length === 0) {
    fail(`${TOOLS} lists no bundledComponents for dotlottieWeb: name what its wasm bundles`);
    return out;
  }
  const section = dotlottieSection(notices);
  if (section === "") {
    fail(`${NOTICES} has no dotlottie-web section (\`${SECTION} …\`)`);
    return out;
  }
  const apache = apacheText(notices) !== "";
  if (sectionOf(notices, THORVG) === "") fail(`${NOTICES} has no thorvg section, whose texts dotlottie-web's thorvg shares`);
  for (const c of components) {
    const named = section.includes(`\`${c.name}\``);
    const versioned = c.version === undefined || section.includes(`\`${c.name}\` ${c.version}`);
    if (!named || !versioned) fail(`dotlottie-web bundles \`${c.name}\`${c.version === undefined ? "" : ` ${c.version}`}, which ${NOTICES}'s dotlottie-web section does not name`);
    if (c.takenUnder === "Apache-2.0") {
      if (!apache) fail(`dotlottie-web bundles \`${c.name}\` taken under Apache-2.0, and Apache-2.0's text is not in ${NOTICES}`);
    } else if (typeof c.text !== "string" || c.text === "") {
      fail(`dotlottie-web bundles \`${c.name}\` taken under ${c.takenUnder}, names no text (its \`### dotlottie-web: …\` heading) in ${TOOLS}`);
    } else if (!section.split("\n").some((l) => l.startsWith(`### dotlottie-web: ${c.text}`))) {
      fail(`dotlottie-web bundles \`${c.name}\` (${c.licence}), whose text has no heading \`### dotlottie-web: ${c.text}\` in the dotlottie-web section`);
    }
  }
  return out;
}

/** The gate over the repository at `root`. */
export function checkRoot(root) {
  const read = (p) => (existsSync(join(root, p)) ? readFileSync(join(root, p), "utf8") : null);
  const tools = read(TOOLS);
  const notices = read(NOTICES);
  if (tools === null) return [`NOTICE_VENDORED: ${TOOLS} does not exist`];
  if (notices === null) return [`NOTICE_VENDORED: ${NOTICES} does not exist`];
  return check({ tools: JSON.parse(tools), notices });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(checkRoot(rootArg()));
