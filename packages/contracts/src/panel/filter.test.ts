// The partition request filter's TypeScript twin (plan 8K Task 16), held to the golden cases
// `fin-plugin-api`'s `panel::filter` exports (`PANEL_TABLES.filterCases`).
import { expect, test } from "vitest";
import { PANEL_TABLES } from "../generated/panel-tables.ts";
import { requestAllowed } from "./filter.ts";
import { base32Lower, panelHost, panelOrigin } from "./url.ts";

const A = { id: "@acme/storyboard", treeHash: "3f9a0c1d2e4b5a69788796a5b4c3d2e1f00112233445566778899aabbccddeef" };
const HASH_B = "c0ffee00112233445566778899aabbccddeeff00112233445566778899aabbcc";
const LONGEST = { id: `@p${"u".repeat(37)}b/n${"a".repeat(62)}e`, treeHash: `${"0".repeat(63)}1` };

test("filter_matches_golden_cases", () => {
  expect(PANEL_TABLES.filterCases.length).toBeGreaterThan(30);
  for (const c of PANEL_TABLES.filterCases) {
    expect(requestAllowed(c.instancePackage, { url: c.requestUrl, resourceType: c.resourceType }), `${c.requestUrl} as ${c.resourceType}`).toBe(c.allowed);
  }
});

test("filter_needs_no_frame_map", () => {
  // The predicate takes the instance and the request, never a frame id: one partition per instance.
  expect(requestAllowed.length).toBe(2);
  const own = `${panelOrigin(A)}/ui/panel.html`;
  // The same request answers the same whichever frame of the partition makes it.
  for (const resourceType of ["subFrame", "script", "image"]) expect(requestAllowed(A, { url: own, resourceType })).toBe(true);
});

test("filter_refuses_other_package_and_scheme_wide_match", () => {
  const other = panelOrigin({ id: "@other/tool", treeHash: HASH_B })!;
  const otherVersion = panelOrigin({ ...A, treeHash: HASH_B })!;
  for (const origin of [other, otherVersion]) expect(requestAllowed(A, { url: `${origin}/ui/panel.html`, resourceType: "subFrame" })).toBe(false);
  for (const url of ["fin-panel:///ui/panel.html", "fin-panel://x/ui/panel.html", `${panelOrigin(A)}.evil/ui/panel.html`]) {
    expect(requestAllowed(A, { url, resourceType: "subFrame" }), url).toBe(false);
  }
});

test("frame_document_allowed_only_as_main_frame", () => {
  const url = `${PANEL_TABLES.frameOrigin}/frame.html`;
  for (const resourceType of PANEL_TABLES.resourceTypes) {
    expect(requestAllowed(A, { url, resourceType }), resourceType).toBe(resourceType === "mainFrame");
  }
});

test("origin_host_label_safe_for_scoped_id", () => {
  expect(panelHost(A)).toBe("h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme");
  const host = panelHost(LONGEST)!;
  const [hash, name, publisher, ...more] = host.split(".");
  expect(more).toEqual([]);
  expect(hash).toMatch(/^[a-z2-7]{52}$/);
  expect(`@${publisher}/${name}`).toBe(LONGEST.id);
  expect(host).not.toMatch(/[@/:]/);
  expect(base32Lower(new TextEncoder().encode("foobar"))).toBe("mzxw6ytboi");
  expect(panelHost({ ...A, treeHash: A.treeHash.toUpperCase() })).toBeUndefined();
  expect(panelHost({ ...A, id: "acme/storyboard" })).toBeUndefined();
});

test("userinfo_and_raw_scoped_id_refused", () => {
  const host = panelHost(A)!;
  for (const url of [`fin-panel://x@${host}/ui/panel.html`, `fin-panel://${host}@evil/ui/panel.html`, "fin-panel://@acme/storyboard/ui/panel.html"]) {
    expect(requestAllowed(A, { url, resourceType: "subFrame" }), url).toBe(false);
  }
});

test("data_and_blob_marked_unseen_by_filter", () => {
  const unseen = PANEL_TABLES.filterCases.filter((c) => !c.filterSees);
  expect(unseen.some((c) => c.requestUrl.startsWith("data:"))).toBe(true);
  expect(unseen.some((c) => c.requestUrl.startsWith("blob:"))).toBe(true);
  for (const c of unseen) {
    expect(c.requestUrl).toMatch(/^(data|blob):/);
    expect(c.allowed).toBe(false);
    // Were it ever seen, the predicate would refuse it too.
    expect(requestAllowed(c.instancePackage, { url: c.requestUrl, resourceType: c.resourceType })).toBe(false);
  }
});
