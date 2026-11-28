// One test of a current `pcm16m` feed (plan 8C Task 18 re-check): the `pcm16m` stage's `isDone`
// and the analysis side's `pcm16mEntryFor` agree on every entry, so an entry one of them takes
// and the other refuses cannot cycle a file through stale → done (`CACHED`) → passed over.
import type { EntryMeta } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { expect, test } from "vitest";
import { pcm16mStage } from "../src/media/pcm.ts";
import { pcm16mEntryFor } from "../src/plugins/host/calls-analysis.ts";
import { pcmEntry } from "./support/analysis-stage-rig.ts";

const FP = `fp2:${"a".repeat(64)}`;

test("the pcm16m stage's isDone and the analysis feed take the same entries", async () => {
  const base = pcmEntry(FP);
  const p = base.params as Record<string, unknown>;
  const variants: Record<string, EntryMeta> = {
    current: base,
    rate: { ...base, params: { ...p, rate: 8_000 } },
    layout: { ...base, params: { ...p, layout: "stereo" } },
    noFiles: { ...base, files: [] },
    audioVersion: { ...base, params: { ...p, audioVersion: -1 } },
    recipeVersion: { ...base, recipeVersion: base.recipeVersion + 1 },
    renderVersion: { ...base, renderVersion: base.renderVersion + 1 },
    recipe: { ...base, recipe: "pcm48" },
  };
  const seen: Record<string, [boolean, boolean]> = {};
  for (const [name, entry] of Object.entries(variants)) {
    const stage = pcm16mStage({ cache: () => ({ entriesFor: async () => [entry] }) as unknown as MediaCache });
    const done = await Effect.runPromise(stage.isDone!(FP));
    seen[name] = [done, pcm16mEntryFor([entry]) !== undefined];
  }
  for (const [name, [done, taken]] of Object.entries(seen)) expect({ name, done }).toEqual({ name, done: taken });
  expect(seen.current).toEqual([true, true]);
});
