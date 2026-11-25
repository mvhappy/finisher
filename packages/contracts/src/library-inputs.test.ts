// `library.add|set` and `diagnostics.export` take the forms their answers show as well as the
// older ones (#571, decided 2026-11-25).
import { Schema } from "effect";
import { expect, test } from "vitest";
import { DiagnosticsExportPayload } from "./diagnostics.ts";
import { LibraryAddPayload, LibrarySetPayload } from "./library.ts";

const add = Schema.decodeUnknownSync(LibraryAddPayload);

test("a poll is taken tagged, as answers show it, or in its older forms", () => {
  expect(add({ root: "/r", scan: { poll: { kind: "interval", seconds: 120 } } }).scan).toEqual({ poll: 120 });
  expect(add({ root: "/r", scan: { poll: { kind: "demand" } } }).scan).toEqual({ poll: "demand" });
  expect(add({ root: "/r", scan: { poll: 90, full: "manual" } }).scan).toEqual({ poll: 90, full: "manual" });
  expect(add({ root: "/r", scan: { fullScan: "daily" } }).scan).toEqual({ fullScan: "daily" });
  expect(() => add({ root: "/r", scan: { poll: { kind: "interval" } } })).toThrow();
  expect(Schema.decodeUnknownSync(LibrarySetPayload)({ id: "l", scan: { poll: { kind: "demand" } } }).scan).toEqual({ poll: "demand" });
});

test("every kind is taken as [\"*\"] or \"all\"", () => {
  expect(add({ root: "/r", kinds: ["*"] }).kinds).toEqual(["*"]);
  expect(add({ root: "/r", kinds: "all" }).kinds).toBe("all");
});

test("diagnostics.export takes the journal by either name", () => {
  for (const store of ["diagnostics", "journal", "agentTraces"]) expect(Schema.decodeUnknownSync(DiagnosticsExportPayload)({ store }).store).toBe(store);
});
