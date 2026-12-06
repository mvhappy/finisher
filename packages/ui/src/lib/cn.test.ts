import { describe, expect, it } from "vitest";
import { cn, withDefaultSize } from "./cn.ts";

describe("withDefaultSize", () => {
  it("uses the default when the caller sets no size", () => {
    expect(withDefaultSize("size-5", undefined)).toBe("size-5");
    expect(withDefaultSize("size-5", "text-ink shrink-0")).toBe("size-5 text-ink shrink-0");
  });

  it("drops the default when the caller sets a size, so the stylesheet's order cannot pick the wrong one", () => {
    expect(withDefaultSize("size-5", "size-4")).toBe("size-4");
    expect(withDefaultSize("size-5", "ms-auto size-3.5 text-ink")).toBe("ms-auto size-3.5 text-ink");
    expect(withDefaultSize("size-6", "size-[1.125rem]")).toBe("size-[1.125rem]");
  });

  it("keeps the default beside a size that applies only in some condition", () => {
    expect(withDefaultSize("size-5", "pointer-coarse:size-10")).toBe("size-5 pointer-coarse:size-10");
    expect(withDefaultSize("size-5", "sm:size-6 text-ink")).toBe("size-5 sm:size-6 text-ink");
  });

  it("does not take another utility for a size", () => {
    expect(withDefaultSize("size-5", "bg-size-[auto_100%]")).toBe("size-5 bg-size-[auto_100%]");
  });
});

describe("cn", () => {
  it("joins class names and drops falsy values", () => {
    expect(cn("a", false, undefined, "b")).toBe("a b");
  });
});
