// The error catalogue's helpers (arch D51, #323) over the generated `errors.ts`: no behaviour
// change, so every code of the console's old tables exits as before.
import { describe, expect, test } from "vitest";
import { exitCodeOf as oldExitCodeOf, FIN_ERROR_CODES } from "../../../apps/finisherd/src/console/exit-codes.ts";
import catalogue from "../errors.json" with { type: "json" };
import { classOf, ERROR_CLASS, EXIT, exitCodeOf, isKnownCode } from "./error-catalogue.ts";

describe("error catalogue", () => {
  test("exitCodeOf equals the old console table for every old code", () => {
    for (const code of FIN_ERROR_CODES) expect(exitCodeOf(code), code).toBe(oldExitCodeOf(code));
  });

  test("the catalogue holds exactly the old codes", () => {
    expect(Object.keys(ERROR_CLASS).sort()).toEqual([...FIN_ERROR_CODES].sort());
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
});
