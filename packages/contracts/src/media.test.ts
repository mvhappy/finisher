// `media.url`'s payload (6F frozen interfaces): the entry form `{key, file}` and the graphic
// asset form `{projectId, asset, branch?}` (plan Decision 17).
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { MediaUrlPayload } from "./media.ts";

describe("MediaUrlPayload", () => {
  const decode = Schema.decodeUnknownSync(MediaUrlPayload);
  test("both forms decode", () => {
    expect(decode({ key: "k", file: "proxy.mp4" })).toEqual({ key: "k", file: "proxy.mp4" });
    expect(decode({ projectId: "01jp", asset: "as1" })).toEqual({ projectId: "01jp", asset: "as1" });
    expect(decode({ projectId: "01jp", asset: "as1", branch: "main" })).toEqual({ projectId: "01jp", asset: "as1", branch: "main" });
  });
  test("neither form, or half of one, is refused", () => {
    for (const bad of [{}, { key: "k" }, { file: "f" }, { projectId: "01jp" }, { asset: "as1" }, { projectId: 1, asset: "as1" }, { projectId: "01jp", asset: "as1", branch: 2 }]) {
      expect(() => decode(bad), JSON.stringify(bad)).toThrow();
    }
  });
});
