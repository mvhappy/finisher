import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { check, checkRoot, dotlottieSection, hasText, vendoredNotices } from "./check-vendored-notices.mjs";

// The vendored dotlottie-web's notices (6F Task 17 review B3 and its re-check): every component its
// wasm bundles, as third_party/preview-tools.json lists it, is named in THIRD_PARTY_NOTICES.md's
// dotlottie-web section with its exact version, and each of its licence texts (`texts`: the
// headings) is in the NOTICES.md shipped beside it with its text under the heading; or it is taken
// under Apache-2.0, whose text that file carries once.

const COMPONENTS = [
  { name: "dotlottie-web", version: "0.82.1", licence: "MIT", takenUnder: "MIT", texts: ["### dotlottie-web: MIT"] },
  { name: "oorandom", version: "11.1.5", licence: "MIT", takenUnder: "MIT", texts: ["### dotlottie-web: oorandom's MIT"] },
  { name: "thorvg", version: "ce12cdd0", licence: "MIT AND FTL AND MPL-2.0", takenUnder: "MIT AND FTL AND MPL-2.0", texts: ["### thorvg: MIT", "### thorvg: the FreeType License", "### thorvg: MPL-2.0"] },
  { name: "once_cell", version: "1.21.4", licence: "MIT OR Apache-2.0", takenUnder: "Apache-2.0" },
];
const FTL = "### thorvg: the FreeType License (`src/renderer/cpu_engine/tvgSwRle.cpp`)\n```text\nThe FreeType Project LICENSE\n```\n";
const MPL = "### thorvg: MPL-2.0 (`src/loaders/lottie/tvgLottieInterpolator.cpp`)\nThe file's notice:\n```text\nThis Source Code Form is subject to the terms of the Mozilla Public License\n```\n";
const THORVG = `## thorvg (MIT AND …)\n### thorvg: MIT (\`LICENSE\`)\n\`\`\`text\nMIT License\n\`\`\`\n${FTL}${MPL}`;
// A licence text inside the section may have its own `## ` headings (Blue Oak's do).
const SECTION =
  "## dotlottie-web (MIT) — the preview\nbundles `dotlottie-web` 0.82.1, `oorandom` 11.1.5, `thorvg` ce12cdd0 and `once_cell` 1.21.4.\n\n" +
  "### dotlottie-web: MIT (`LICENSE`)\n```text\nCopyright (c) 2023 LottieFiles.com\n```\n" +
  "### dotlottie-web: a fenced text\n```text\n## Purpose\n```\n" +
  "### dotlottie-web: oorandom's MIT (`LICENSE-MIT`)\n```text\nCopyright (c) 2019 Simon Heath\n```\n";
const APACHE = "## vo-aacenc\n### vo-aacenc: Apache License 2.0 (`COPYING`)\n```text\nApache License\nVersion 2.0, January 2004\n```\n";
const notices = (section = SECTION, thorvg = THORVG) => `# Third-party notices\n\n${thorvg}\n${section}\n## whisper.cpp (MIT)\nnot this one: \`tinyrlibc\`\n\n${APACHE}`;
const tools = (components = COMPONENTS, version = "0.82.1") => ({ dotlottieWeb: { version, bundledComponents: components } });

test("vendored_notices_complete_passes", () => {
  assert.deepEqual(check({ tools: tools(), notices: notices() }), []);
  // The section ends at the next top-level heading.
  assert.match(dotlottieSection(notices()), /oorandom's MIT/);
  assert.doesNotMatch(dotlottieSection(notices()), /whisper|tinyrlibc/);
});

test("vendored_component_without_its_notice_fails", () => {
  const more = [...COMPONENTS, { name: "tinyrlibc", version: "0.5.1", licence: "BlueOak-1.0.0 AND BSD-3-Clause", takenUnder: "BlueOak-1.0.0 AND BSD-3-Clause", texts: ["### dotlottie-web: tinyrlibc's `LICENCES.md`"] }];
  const out = check({ tools: tools(more), notices: notices() });
  // Named elsewhere in the file is not named in the section; and its text is missing.
  assert.deepEqual(out, [
    "NOTICE_VENDORED: dotlottie-web bundles `tinyrlibc` 0.5.1, which THIRD_PARTY_NOTICES.md's dotlottie-web section does not name",
    "NOTICE_VENDORED: dotlottie-web bundles `tinyrlibc` (BlueOak-1.0.0 AND BSD-3-Clause), and the NOTICES.md shipped beside it has no `### dotlottie-web: tinyrlibc's `LICENCES.md`` text",
  ]);
});

test("thorvg_texts_guarded", () => {
  // The re-check's probe: thorvg's FreeType or MPL-2.0 text deleted (heading and all), or its
  // heading kept with the text under it gone.
  const noFtl = notices(SECTION, THORVG.replace(FTL, ""));
  assert.deepEqual(check({ tools: tools(), notices: noFtl }), [
    "NOTICE_VENDORED: dotlottie-web bundles `thorvg` (MIT AND FTL AND MPL-2.0), and the NOTICES.md shipped beside it has no `### thorvg: the FreeType License` text",
  ]);
  const noMpl = notices(SECTION, THORVG.replace(MPL, ""));
  assert.match(check({ tools: tools(), notices: noMpl }).join("\n"), /no `### thorvg: MPL-2\.0` text/);
  const emptyFtl = notices(SECTION, THORVG.replace(FTL, "### thorvg: the FreeType License (`tvgSwRle.cpp`)\n\n"));
  assert.match(check({ tools: tools(), notices: emptyFtl }).join("\n"), /no `### thorvg: the FreeType License` text/);
});

test("vendored_component_rules", () => {
  // The version is the whole token: 11.1.5 is not 11.1.50.
  const longer = notices(SECTION.replace("`oorandom` 11.1.5,", "`oorandom` 11.1.50,"));
  assert.match(check({ tools: tools(), notices: longer }).join("\n"), /`oorandom` 11\.1\.5, which/);
  // A component taken under its own licence must list its texts.
  const noTexts = COMPONENTS.map((c) => (c.name === "oorandom" ? { ...c, texts: [] } : c));
  assert.match(check({ tools: tools(noTexts), notices: notices() }).join("\n"), /taken under MIT, lists no texts/);
  assert.match(check({ tools: tools(), notices: notices().replace(APACHE, "") }).join("\n"), /Apache-2\.0's text is not in the NOTICES\.md/);
  assert.match(check({ tools: tools(), notices: "# none\n" }).join("\n"), /has no dotlottie-web section/);
  assert.match(check({ tools: tools([]), notices: notices() }).join("\n"), /lists no bundledComponents/);
});

test("dotlottie_web_upgrade_is_noticed", () => {
  // The package pinned moved (0.90.0) and the component list did not: the list is stale.
  assert.deepEqual(check({ tools: tools(COMPONENTS, "0.90.0"), notices: notices() }), [
    "NOTICE_VENDORED: dotlottieWeb.version is 0.90.0, its bundledComponents list `dotlottie-web` 0.82.1: list what the new release bundles",
  ]);
  const missing = COMPONENTS.filter((c) => c.name !== "dotlottie-web");
  assert.match(check({ tools: tools(missing), notices: notices() }).join("\n"), /bundledComponents list no `dotlottie-web`/);
});

test("vendored_notices_stand_alone", () => {
  // What ships beside dotlottie-web: its section, thorvg's and the Apache-2.0 text, nothing else.
  const v = vendoredNotices(notices());
  assert.match(v, /^## dotlottie-web/);
  assert.match(v, /## thorvg[\s\S]*MIT License/);
  assert.match(v, /Apache License\nVersion 2\.0/);
  assert.doesNotMatch(v, /whisper/);
  assert.equal(vendoredNotices(notices(SECTION, "")), "");
  assert.match(check({ tools: tools(), notices: notices(SECTION, "") }).join("\n"), /no thorvg section/);
});

test("the gate runs on a repository", () => {
  const root = fixtureRoot({ "third_party/preview-tools.json": JSON.stringify(tools()), "THIRD_PARTY_NOTICES.md": notices() });
  assert.equal(runGate("./check-vendored-notices.mjs", ["--root", root]).code, 0);
  const bad = fixtureRoot({ "third_party/preview-tools.json": JSON.stringify(tools()), "THIRD_PARTY_NOTICES.md": "# none\n" });
  const r = runGate("./check-vendored-notices.mjs", ["--root", bad]);
  assert.notEqual(r.code, 0);
  assert.match(r.out, /NOTICE_VENDORED/);
});

test("the real repository's dotlottie-web notices are complete, and the re-check's probe fails", () => {
  assert.equal(runGate("./check-vendored-notices.mjs", []).code, 0);
  // Everything from thorvg's FreeType text to the next section, deleted, as the re-check did.
  const root = fileURLToPath(new URL("..", import.meta.url));
  const real = readFileSync(new URL("../THIRD_PARTY_NOTICES.md", import.meta.url), "utf8");
  const from = real.indexOf("### thorvg: the FreeType License");
  const to = real.indexOf("\n## ", from);
  const probe = fixtureRoot({ "third_party/preview-tools.json": readFileSync(new URL("../third_party/preview-tools.json", import.meta.url), "utf8"), "THIRD_PARTY_NOTICES.md": real.slice(0, from) + real.slice(to + 1) });
  const out = checkRoot(probe).join("\n");
  assert.match(out, /`### thorvg: the FreeType License` text/);
  assert.match(out, /`### thorvg: MPL-2\.0` text/);
  assert.ok(root.length > 0);
});

test("every block under a text heading must hold its text, and headings match whole", () => {
  // The MPL heading has the file's notice, then the full licence: emptying the licence alone fails.
  const two = "### thorvg: MPL-2.0 (`a.cpp`)\nThe file's notice:\n```text\nnotice\n```\nThe licence:\n```text\n```\n";
  assert.equal(hasText(two, "### thorvg: MPL-2.0"), false);
  assert.equal(hasText(two.replace("```text\n```", "```text\nterms\n```"), "### thorvg: MPL-2.0"), true);
  // A heading is matched whole, or followed by a space: `MITx` is not `MIT`.
  assert.equal(hasText("### thorvg: MITx\n```text\nterms\n```\n", "### thorvg: MIT"), false);
  assert.equal(hasText("### thorvg: MIT (src)\n```text\nterms\n```\n", "### thorvg: MIT"), true);
});

test("the real file's MPL licence emptied under its notice fails", () => {
  const real = readFileSync(new URL("../THIRD_PARTY_NOTICES.md", import.meta.url), "utf8");
  const at = real.indexOf("### thorvg: MPL-2.0");
  const first = real.indexOf("```\n", real.indexOf("```text", at) + 7);
  const open = real.indexOf("```text\n", first) + "```text\n".length;
  const close = real.indexOf("\n```", open);
  const probe = fixtureRoot({ "third_party/preview-tools.json": readFileSync(new URL("../third_party/preview-tools.json", import.meta.url), "utf8"), "THIRD_PARTY_NOTICES.md": real.slice(0, open) + real.slice(close + 1) });
  assert.match(checkRoot(probe).join("\n"), /`### thorvg: MPL-2\.0` text/);
});
