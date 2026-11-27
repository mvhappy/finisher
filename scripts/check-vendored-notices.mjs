// Vendored notices (6F Task 17 review B3). `@finisher/preview`'s `dist/` ships dotlottie-web as
// installed (`scripts/build-preview.mjs` copies its `index.js` and wasm into
// `dist/vendor/dotlottie-web/`, with THIRD_PARTY_NOTICES.md's dotlottie-web section as
// `NOTICES.md`), and no other gate sees an npm package's bundled code (check-notices walks the Cargo
// graph). So: every component `third_party/preview-tools.json` `dotlottieWeb.bundledComponents`
// lists (each `{name, version?, licence, takenUnder, texts?}`) must be
// - named in backticks in the notices' dotlottie-web section, with its exact version (a whole
//   token) when one is listed; and the list must be of the release pinned (its `dotlottie-web`
//   entry's version is `dotlottieWeb.version`);
// - given each of its licence texts: every heading of `texts` in the NOTICES.md shipped beside it
//   (the dotlottie-web and thorvg sections and the Apache-2.0 text) with a non-empty fenced text
//   under it; or, when it is taken under Apache-2.0, that Apache License 2.0 text.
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

/**
 * Whether `text` has `heading` (whole, or followed by a space: `### thorvg: MIT (src)`, never
 * `### thorvg: MITx`) with at least one fenced block under it before the next heading, and every
 * such block non-empty: a heading may hold a file's notice and then the licence, and an emptied
 * licence under a kept notice fails.
 */
export function hasText(text, heading) {
  const lines = text.split("\n");
  const at = lines.findIndex((l) => l === heading || l.startsWith(`${heading} `));
  if (at < 0) return false;
  let fenced = false;
  let body = 0;
  let blocks = 0;
  for (const l of lines.slice(at + 1)) {
    if (!fenced && /^#{1,3} /.test(l)) break;
    if (l.startsWith("```")) {
      if (fenced) {
        if (body === 0) return false;
        blocks++;
      }
      fenced = !fenced;
      body = 0;
    } else if (fenced && l.trim() !== "") body++;
  }
  return blocks > 0 && !fenced;
}

/** `\`name\` version` as a whole token (11.1.5 is not 11.1.50). */
const versionNamed = (section, name, version) => new RegExp(`\`${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\` ${version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?![\\w-]|\\.\\w)`).test(section);

/** Violation lines for `tools` (preview-tools.json, parsed) against the `notices` text. */
export function check({ tools, notices }) {
  const out = [];
  const fail = (m) => out.push(`NOTICE_VENDORED: ${m}`);
  const components = tools?.dotlottieWeb?.bundledComponents;
  if (!Array.isArray(components) || components.length === 0) {
    fail(`${TOOLS} lists no bundledComponents for dotlottieWeb: name what its wasm bundles`);
    return out;
  }
  // The list is of the release pinned: a new release is a new list.
  const self = components.find((c) => c.name === "dotlottie-web");
  if (self === undefined) fail(`dotlottieWeb's bundledComponents list no \`dotlottie-web\` (the package itself, at dotlottieWeb.version)`);
  else if (self.version !== tools.dotlottieWeb.version)
    fail(`dotlottieWeb.version is ${tools.dotlottieWeb.version}, its bundledComponents list \`dotlottie-web\` ${self.version}: list what the new release bundles`);
  const section = dotlottieSection(notices);
  if (section === "") {
    fail(`${NOTICES} has no dotlottie-web section (\`${SECTION} …\`)`);
    return out;
  }
  if (sectionOf(notices, THORVG) === "") fail(`${NOTICES} has no thorvg section, whose texts dotlottie-web's thorvg shares`);
  // What ships beside dotlottie-web, so what each text must be in.
  const shipped = [section, sectionOf(notices, THORVG), apacheText(notices)].join("\n\n");
  for (const c of components) {
    const named = section.includes(`\`${c.name}\``);
    const versioned = c.version === undefined || versionNamed(section, c.name, c.version);
    if (!named || !versioned) fail(`dotlottie-web bundles \`${c.name}\`${c.version === undefined ? "" : ` ${c.version}`}, which ${NOTICES}'s dotlottie-web section does not name`);
    if (c.takenUnder === "Apache-2.0") {
      if (apacheText(notices) === "") fail(`dotlottie-web bundles \`${c.name}\` taken under Apache-2.0, and Apache-2.0's text is not in the NOTICES.md shipped beside it`);
    } else if (!Array.isArray(c.texts) || c.texts.length === 0) {
      fail(`dotlottie-web bundles \`${c.name}\` taken under ${c.takenUnder}, lists no texts (their headings) in ${TOOLS}`);
    } else {
      for (const t of c.texts) if (!hasText(shipped, t)) fail(`dotlottie-web bundles \`${c.name}\` (${c.licence}), and the NOTICES.md shipped beside it has no \`${t}\` text`);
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
