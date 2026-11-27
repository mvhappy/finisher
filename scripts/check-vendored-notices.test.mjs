import { test } from "node:test";
import assert from "node:assert/strict";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { check, dotlottieSection, vendoredNotices } from "./check-vendored-notices.mjs";

// The vendored dotlottie-web's notices (6F Task 17 review B3): every component its wasm bundles,
// as third_party/preview-tools.json lists it, is named in THIRD_PARTY_NOTICES.md's dotlottie-web
// section with its version, and its licence text is there (or Apache-2.0's, carried once).

const COMPONENTS = [
  { name: "oorandom", version: "11.1.5", licence: "MIT", takenUnder: "MIT", text: "oorandom's MIT" },
  { name: "once_cell", version: "1.21.4", licence: "MIT OR Apache-2.0", takenUnder: "Apache-2.0" },
];
// A licence text inside the section may have its own `## ` headings (Blue Oak's do).
const SECTION = "## dotlottie-web (MIT) — the preview\nbundles `oorandom` 11.1.5 and `once_cell` 1.21.4.\n\n### dotlottie-web: a fenced text\n```text\n## Purpose\n```\n### dotlottie-web: oorandom's MIT (`LICENSE-MIT`)\n```text\nCopyright (c) 2019 Simon Heath\n```\n";
const APACHE = "## vo-aacenc\n### vo-aacenc: Apache License 2.0 (`COPYING`)\n```text\nApache License\nVersion 2.0, January 2004\n```\n";
const THORVG = "## thorvg (MIT AND …)\n### thorvg: MIT (`LICENSE`)\n```text\nMIT License\n```\n";
const notices = (section = SECTION) => `# Third-party notices\n\n${THORVG}\n${section}\n## whisper.cpp (MIT)\nnot this one: \`tinyrlibc\`\n\n${APACHE}`;
const tools = (components = COMPONENTS) => ({ dotlottieWeb: { bundledComponents: components } });

test("vendored_notices_complete_passes", () => {
  assert.deepEqual(check({ tools: tools(), notices: notices() }), []);
  // The section ends at the next top-level heading.
  assert.match(dotlottieSection(notices()), /oorandom's MIT/);
  assert.doesNotMatch(dotlottieSection(notices()), /whisper|tinyrlibc/);
});

test("vendored_component_without_its_notice_fails", () => {
  const more = [...COMPONENTS, { name: "tinyrlibc", version: "0.5.1", licence: "BlueOak-1.0.0 AND BSD-3-Clause", takenUnder: "BlueOak-1.0.0 AND BSD-3-Clause", text: "tinyrlibc's `LICENCES.md`" }];
  const out = check({ tools: tools(more), notices: notices() });
  // Named elsewhere in the file is not named in the section; and its text is missing.
  assert.deepEqual(out, [
    "NOTICE_VENDORED: dotlottie-web bundles `tinyrlibc` 0.5.1, which THIRD_PARTY_NOTICES.md's dotlottie-web section does not name",
    "NOTICE_VENDORED: dotlottie-web bundles `tinyrlibc` (BlueOak-1.0.0 AND BSD-3-Clause), whose text has no heading `### dotlottie-web: tinyrlibc's `LICENCES.md`` in the dotlottie-web section",
  ]);
});

test("vendored_notices_stand_alone", () => {
  // What ships beside dotlottie-web: its section, thorvg's and the Apache-2.0 text, nothing else.
  const v = vendoredNotices(notices());
  assert.match(v, /^## dotlottie-web/);
  assert.match(v, /## thorvg[\s\S]*MIT License/);
  assert.match(v, /Apache License\nVersion 2\.0/);
  assert.doesNotMatch(v, /whisper/);
  assert.equal(vendoredNotices(notices().replace(THORVG, "")), "");
  assert.match(check({ tools: tools(), notices: notices().replace(THORVG, "") }).join("\n"), /no thorvg section/);
});

test("vendored_component_rules", () => {
  // A version the section does not state, a licence other than Apache-2.0 without a text, and
  // Apache-2.0 without its text anywhere in the file.
  const wrongVersion = [{ ...COMPONENTS[0], version: "11.1.4" }];
  assert.match(check({ tools: tools(wrongVersion), notices: notices() }).join("\n"), /`oorandom` 11\.1\.4/);
  const noText = [{ name: "oorandom", version: "11.1.5", licence: "MIT", takenUnder: "MIT" }];
  assert.match(check({ tools: tools(noText), notices: notices() }).join("\n"), /taken under MIT, names no text/);
  assert.match(check({ tools: tools(), notices: notices().replace(APACHE, "") }).join("\n"), /Apache-2\.0's text is not in THIRD_PARTY_NOTICES\.md/);
  assert.match(check({ tools: tools(), notices: "# none\n" }).join("\n"), /has no dotlottie-web section/);
  assert.match(check({ tools: tools([]), notices: notices() }).join("\n"), /lists no bundledComponents/);
});

test("the gate runs on a repository", () => {
  const root = fixtureRoot({ "third_party/preview-tools.json": JSON.stringify(tools()), "THIRD_PARTY_NOTICES.md": notices() });
  assert.equal(runGate("./check-vendored-notices.mjs", ["--root", root]).code, 0);
  const bad = fixtureRoot({ "third_party/preview-tools.json": JSON.stringify(tools()), "THIRD_PARTY_NOTICES.md": "# none\n" });
  const r = runGate("./check-vendored-notices.mjs", ["--root", bad]);
  assert.notEqual(r.code, 0);
  assert.match(r.out, /NOTICE_VENDORED/);
});

test("the real repository's dotlottie-web notices are complete", () => {
  assert.equal(runGate("./check-vendored-notices.mjs", []).code, 0);
});
