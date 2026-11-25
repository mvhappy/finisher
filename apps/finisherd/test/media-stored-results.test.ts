// A media job's result is stored with its job row in the shape it was written in (#571 review:
// stored shapes never change): one written before the output pass is read with its keys renamed
// as answers name them now (`media/join.ts` `renamed`, used by the proxy and waveform answers).
import { expect, test } from "vitest";
import { renamed } from "../src/media/join.ts";

test("a result stored before a rename answers with the new keys", () => {
  const proxy = { key: "k", decoder: "dav1d", size: { width: 960, height: 540 }, frames: 3 };
  expect(renamed(proxy, { decoder: "decoderName", size: "dimensions" })).toEqual({ key: "k", decoderName: "dav1d", dimensions: { width: 960, height: 540 }, frames: 3 });
  expect(renamed({ key: "k", levels: 4 }, { levels: "levelsTotal" })).toEqual({ key: "k", levelsTotal: 4 });
});

test("a result stored with the new keys is left as it is", () => {
  const now = { key: "k", decoderName: "dav1d", dimensions: { width: 1, height: 1 } };
  expect(renamed(now, { decoder: "decoderName", size: "dimensions" })).toEqual(now);
  expect(renamed({ levelsTotal: 2, levels: [1] }, { levels: "levelsTotal" })).toEqual({ levelsTotal: 2, levels: [1] });
});
