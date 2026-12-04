// The frame document's CSP names the instance's package origin (`frameDocumentHeaders`,
// `plugins/ui/panel/headers.ts`): computed from the package, never spliced from a caller's
// string, so a `;`, a space or a `*` cannot reach the header as a directive or a source.
import { PANEL_TABLES, panelOrigin } from "@finisher/contracts/panel";
import { expect, test } from "vitest";
import { frameDocumentHeaders } from "../src/plugins/ui/panel/headers.ts";

const HASH = "ab".repeat(32);

test("the frame CSP names the package's own origin", () => {
  const pkg = { id: "@acme/storyboard", treeHash: HASH };
  const csp = frameDocumentHeaders(pkg)["Content-Security-Policy"]!;
  expect(csp).toContain(`frame-src ${panelOrigin(pkg)!};`);
  expect(csp).not.toContain(PANEL_TABLES.framePanelOriginToken);
});

test("a package with no panel origin cannot reach the header", () => {
  for (const pkg of [
    { id: "@acme/story; script-src *", treeHash: HASH },
    { id: "@acme/story board", treeHash: HASH },
    { id: "@acme/*", treeHash: HASH },
    { id: "@acme/storyboard", treeHash: "*" },
    { id: "@acme/storyboard", treeHash: `${HASH}; script-src *` },
  ]) {
    expect(() => frameDocumentHeaders(pkg), pkg.id).toThrow(/panel origin/);
  }
});
