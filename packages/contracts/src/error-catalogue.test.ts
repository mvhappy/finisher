// The error catalogue's helpers (arch D51, #323) over the generated `errors.ts`: every code of
// fin-errors' ledger (`tests/data/classes.txt`, append-only) has that class here.
import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import catalogue from "../errors.json" with { type: "json" };
import { Schema } from "effect";
import { classOf, ERROR_CLASS, EXIT, exitCodeOf, isKnownCode } from "./error-catalogue.ts";
import { ERROR_CLASS as TABLE } from "./generated/error-class.ts";
import { FinError } from "./errors.ts";
import { FinErrorDataSchema } from "./jobs.ts";

describe("error catalogue", () => {
  const ledger = readFileSync(new URL("../../../crates/fin-errors/tests/data/classes.txt", import.meta.url), "utf8")
    .split("\n")
    .filter((l) => l !== "")
    .map((l) => l.split("\t") as [string, string]);

  test("every ledger code has its ledger class, and exits with it", () => {
    expect(ledger.length).toBeGreaterThan(300);
    for (const [code, cls] of ledger) {
      expect(classOf(code), code).toBe(cls);
      expect(exitCodeOf(code), code).toBe(EXIT[cls as keyof typeof EXIT]);
    }
  });

  test("the catalogue holds exactly the ledger's codes", () => {
    expect(Object.keys(ERROR_CLASS).sort()).toEqual(ledger.map(([c]) => c).sort());
  });

  test("an unknown code is internal (exit 6) and not known; so is an Object.prototype name", () => {
    for (const code of ["NO_SUCH_CODE_EVER", "toString", "__proto__", "constructor", ""]) {
      expect(exitCodeOf(code), code).toBe(EXIT.internal);
      expect(classOf(code), code).toBe("internal");
      expect(isKnownCode(code), code).toBe(false);
    }
    expect(isKnownCode("SCOPE_DENIED")).toBe(true);
    expect(classOf("SCOPE_DENIED")).toBe("denied");
    expect(exitCodeOf("APPROVAL_PENDING")).toBe(8);
  });

  test("errors.json and the generated classes agree, sorted by code", () => {
    const codes = catalogue.codes.map((c) => c.code);
    expect(codes).toEqual([...codes].sort());
    expect(Object.fromEntries(catalogue.codes.map((c) => [c.code, c.class]))).toEqual(ERROR_CLASS);
  });

  // Task 3b (#323): the class a server stamps is used only for a code this reader does not know.
  test("a known code keeps its own row's class whatever the wire says", () => {
    expect(classOf("CONFLICT", "unavailable")).toBe("conflict");
    expect(exitCodeOf("CONFLICT", "unavailable")).toBe(EXIT.conflict);
    expect(classOf("SCOPE_DENIED", "internal")).toBe("denied");
  });

  test("an unknown code takes a valid wire class; an unknown class value, or none, is internal", () => {
    expect(classOf("NO_SUCH_CODE_EVER", "unavailable")).toBe("unavailable");
    expect(exitCodeOf("NO_SUCH_CODE_EVER", "unavailable")).toBe(EXIT.unavailable);
    expect(exitCodeOf("NO_SUCH_CODE_EVER", "pending")).toBe(EXIT.pending);
    for (const wire of ["sometimes", "Unavailable", "toString", "__proto__", "", undefined, 5, null]) {
      expect(classOf("NO_SUCH_CODE_EVER", wire), String(wire)).toBe("internal");
      expect(exitCodeOf("NO_SUCH_CODE_EVER", wire), String(wire)).toBe(EXIT.internal);
    }
  });

  test("FinError round-trips with and without class, and takes a class it does not know", () => {
    const codec = FinError;
    for (const e of [
      new FinError({ code: "CONFLICT", message: "m", details: {} }),
      new FinError({ code: "NEWER_CODE", message: "m", details: {}, class: "unavailable" }),
      new FinError({ code: "NEWER_CODE", message: "m", details: {}, class: "a-newer-class" }),
    ]) {
      const wire = Schema.encodeUnknownSync(codec)(e) as Record<string, unknown>;
      expect(Object.hasOwn(wire, "class")).toBe(e.class !== undefined);
      const back = Schema.decodeUnknownSync(codec)(wire) as FinError;
      expect([back.code, back.class]).toEqual([e.code, e.class]);
    }
  });

  test("FinErrorData round-trips with and without class (a job row's or a node's error)", () => {
    for (const e of [
      { code: "CONFLICT", message: "m", details: {} },
      { code: "NEWER_CODE", message: "m", details: {}, fix: "f", class: "unavailable" },
    ]) {
      const back = Schema.decodeUnknownSync(FinErrorDataSchema)(Schema.encodeUnknownSync(FinErrorDataSchema)(e));
      expect(back).toEqual(e);
    }
  });

  test("the class table stands alone: no import (the preview loads nothing of Effect), the same rows", () => {
    const source = readFileSync(new URL("./generated/error-class.ts", import.meta.url), "utf8");
    expect(source).not.toMatch(/^\s*import\b/m);
    expect(TABLE).toBe(ERROR_CLASS);
  });
});
