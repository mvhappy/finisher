// The models picker's view model (plan 8C Task 29): framework-free, over `models.list` and
// `models.watch`; its rows and its choose action, which the client's settings panel renders.
import type { ModelInfo } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { Schema } from "effect";
import { ModelEventSchema } from "./analysis-models.ts";
import { makeModelPicker, pickerApply, pickerInit, pickerRows, chooseRequests } from "./model-picker.ts";

const info = (over: Partial<ModelInfo>): ModelInfo => ({ id: "vad", sha256: "a".repeat(64), bytes: 2_327_524, licence: "MIT", plugins: ["@finisher/speech"], chosen: false, received: 0, ...over });

const LIST = {
  models: [
    info({ id: "parakeet-tdt-0.6b-v2", sha256: "b".repeat(64), bytes: 2_513_082_883, licence: "CC-BY-4.0", attribution: "Parakeet by NVIDIA, CC BY 4.0", languages: ["en"] }),
    info({ id: "silero-vad", state: "ready", received: 2_327_524, chosen: true, chosenBy: ["@finisher/speech"] }),
    info({ id: "whisper-large-v3-turbo", sha256: "c".repeat(64), bytes: 3_503_275_970, languages: ["uk", "de", "es", "fr", "pt"], state: "failed", error: { code: "MODEL_DOWNLOAD_FAILED", message: "network", details: { model: "whisper", reason: "network" } } as never, chosen: true, chosenBy: ["@finisher/speech"] }),
  ],
};

describe("the models picker", () => {
  test("rows show languages, size, licence and attribution, and the download state", () => {
    const rows = pickerRows(pickerInit(LIST));
    expect(rows.map((r) => [r.id, r.languages, r.size, r.licence, r.state, r.chosen])).toEqual([
      ["parakeet-tdt-0.6b-v2", ["en"], "2.34 GiB", "CC-BY-4.0", "notDownloaded", false],
      ["silero-vad", "all", "2.2 MiB", "MIT", "ready", true],
      ["whisper-large-v3-turbo", ["uk", "de", "es", "fr", "pt"], "3.26 GiB", "MIT", "failed", true],
    ]);
    expect(rows[0]!.attribution).toBe("Parakeet by NVIDIA, CC BY 4.0");
    expect(rows[2]!.error).toBe("MODEL_DOWNLOAD_FAILED");
    expect(rows[1]!.progress).toBe(1);
  });

  test("watch events move a row's state and progress; an unknown model is ignored", () => {
    let s = pickerInit(LIST);
    s = pickerApply(s, { event: "state", sha256: "b".repeat(64), id: "parakeet-tdt-0.6b-v2", state: "fetching", received: 1_256_541_441, bytes: 2_513_082_883 });
    const row = pickerRows(s).find((r) => r.id.startsWith("parakeet"))!;
    expect(row.state).toBe("downloading");
    expect(row.progress).toBeCloseTo(0.5, 3);
    s = pickerApply(s, { event: "state", sha256: "b".repeat(64), id: "parakeet-tdt-0.6b-v2", state: "verifying", received: 2_513_082_883, bytes: 2_513_082_883 });
    expect(pickerRows(s).find((r) => r.id.startsWith("parakeet"))!.state).toBe("checking");
    // A failed model fetched again clears its error.
    s = pickerApply(s, { event: "state", sha256: "c".repeat(64), id: "whisper-large-v3-turbo", state: "fetching", received: 0, bytes: 3_503_275_970 });
    expect(pickerRows(s).find((r) => r.id.startsWith("whisper"))!.error).toBeUndefined();
    expect(pickerApply(s, { event: "state", sha256: "f".repeat(64), id: "x", state: "ready", received: 1, bytes: 1 })).toBe(s);
  });

  test("the choose action: one request for the row's plugin, its row from the reply", async () => {
    const shared = info({ id: "silero-vad", plugins: ["@acme/other", "@finisher/speech"] });
    // A row per plugin naming it (review optional 7): each choose is that plugin's alone.
    expect(pickerRows(pickerInit({ models: [shared] })).map((r) => chooseRequests(r, true))).toEqual([
      [{ plugin: "@acme/other", model: "a".repeat(64), chosen: true }],
      [{ plugin: "@finisher/speech", model: "a".repeat(64), chosen: true }],
    ]);
    const sent: unknown[] = [];
    let changes = 0;
    const picker = makeModelPicker({
      choose: async (req) => {
        sent.push(req);
        // Pending while the call runs.
        expect(picker.rows().find((r) => r.sha256 === req.model)!.pending).toBe(true);
        return { model: info({ id: "parakeet-tdt-0.6b-v2", sha256: "b".repeat(64), chosen: req.chosen, chosenBy: req.chosen ? [req.plugin] : [], state: "fetching", languages: ["en"] }) };
      },
      onChange: () => void changes++,
    });
    picker.load(LIST);
    await picker.choose("@finisher/speech", "b".repeat(64), true);
    expect(sent).toEqual([{ plugin: "@finisher/speech", model: "b".repeat(64), chosen: true }]);
    const row = picker.rows().find((r) => r.sha256 === "b".repeat(64))!;
    expect(row).toMatchObject({ chosen: true, state: "downloading", pending: false });
    expect(changes).toBeGreaterThanOrEqual(3);
    // A refusal (a person's only: `HUMAN_ONLY` to anyone else) leaves the row as it was and is reported.
    const refusing = makeModelPicker({ choose: () => Promise.reject({ code: "HUMAN_ONLY", message: "a person's", details: {} }) });
    refusing.load(LIST);
    await expect(refusing.choose("@finisher/speech", "b".repeat(64), true)).rejects.toMatchObject({ code: "HUMAN_ONLY" });
    expect(refusing.rows().find((r) => r.sha256 === "b".repeat(64))).toMatchObject({ chosen: false, pending: false });
    // Watch events flow through the controller too.
    picker.event({ event: "state", sha256: "b".repeat(64), id: "parakeet-tdt-0.6b-v2", state: "ready", received: 2_513_082_883, bytes: 2_513_082_883 });
    expect(picker.rows().find((r) => r.sha256 === "b".repeat(64))!.state).toBe("ready");
  });

  test("a model two plugins name: a row per plugin, pending and chosen per request (review optional 7)", async () => {
    const shared = info({ id: "silero-vad", plugins: ["@acme/other", "@finisher/speech"], chosenBy: ["@acme/other"], chosen: true } as Partial<ModelInfo>);
    const rows = pickerRows(pickerInit({ models: [shared] }));
    expect(rows.map((r) => [r.plugin, r.chosen])).toEqual([
      ["@acme/other", true],
      ["@finisher/speech", false],
    ]);
    expect(chooseRequests(rows[1]!, true)).toEqual([{ plugin: "@finisher/speech", model: "a".repeat(64), chosen: true }]);
    let release: (() => void) | undefined;
    const picker = makeModelPicker({
      choose: (req) =>
        new Promise((resolve, reject) => {
          release = () => (req.plugin === "@finisher/speech" ? reject({ code: "HUMAN_ONLY", message: "a person's", details: {} }) : resolve({ model: shared }));
        }),
    });
    picker.load({ models: [shared] });
    const going = picker.choose("@finisher/speech", "a".repeat(64), true);
    // Only the request's own row is pending.
    expect(picker.rows().map((r) => [r.plugin, r.pending])).toEqual([
      ["@acme/other", false],
      ["@finisher/speech", true],
    ]);
    release!();
    await expect(going).rejects.toMatchObject({ code: "HUMAN_ONLY" });
    // Refused: both rows as they were.
    expect(picker.rows().map((r) => [r.plugin, r.chosen, r.pending])).toEqual([
      ["@acme/other", true, false],
      ["@finisher/speech", false, false],
    ]);
  });

  test("a choice event from models.watch moves its row, and the stream's schema takes it (review optional 5)", () => {
    let s = pickerInit(LIST);
    s = pickerApply(s, { event: "choice", sha256: "b".repeat(64), id: "parakeet-tdt-0.6b-v2", plugin: "@finisher/speech", chosen: true });
    expect(pickerRows(s).find((r) => r.sha256 === "b".repeat(64))!.chosen).toBe(true);
    s = pickerApply(s, { event: "choice", sha256: "a".repeat(64), id: "silero-vad", plugin: "@finisher/speech", chosen: false });
    expect(pickerRows(s).find((r) => r.sha256 === "a".repeat(64))!.chosen).toBe(false);
    const was = process.env.FIN_STRICT_ERRORS;
    process.env.FIN_STRICT_ERRORS = "1";
    try {
      const decode = Schema.decodeUnknownSync(ModelEventSchema as Schema.Codec<unknown>);
      expect(() => decode({ event: "choice", sha256: "b".repeat(64), id: "parakeet-tdt-0.6b-v2", plugin: "@finisher/speech", chosen: true })).not.toThrow();
      expect(() => decode({ event: "state", sha256: "b".repeat(64), id: "x", state: "ready", received: 1, bytes: 1 })).not.toThrow();
      expect(() => decode({ event: "choice", sha256: "b".repeat(64), id: "x", plugin: "@p/q" })).toThrow();
      // The tag names the branch (#848): untagged, or tagged as the other, is refused.
      expect(() => decode({ sha256: "b".repeat(64), id: "x", plugin: "@p/q", chosen: true })).toThrow();
      expect(() => decode({ event: "state", sha256: "b".repeat(64), id: "x", plugin: "@p/q", chosen: true })).toThrow();
    } finally {
      process.env.FIN_STRICT_ERRORS = was;
    }
  });

  test("a download stopped by an unchoice shows as not downloaded, with what arrived (review optional 6)", () => {
    const stopped = info({ id: "big", state: "failed", received: 1_000, bytes: 4_000, error: { code: "MODEL_DOWNLOAD_FAILED", message: "cancelled", details: { model: "big", reason: "cancelled" } } as never });
    expect(pickerRows(pickerInit({ models: [stopped] }))[0]).toMatchObject({ state: "notDownloaded", progress: 0.25 });
    expect(pickerRows(pickerInit({ models: [stopped] }))[0]!.error).toBeUndefined();
  });

  test("replies apply to the state when they arrive: concurrent chooses and watch events meanwhile (re-check N2)", async () => {
    const releases: Array<() => void> = [];
    const replyFor = (req: { plugin: string; model: string; chosen: boolean }) => {
      const base = LIST.models.find((m) => m.sha256 === req.model)!;
      return { model: { ...base, chosen: req.chosen, chosenBy: req.chosen ? [req.plugin] : [] } };
    };
    const picker = makeModelPicker({ choose: (req) => new Promise((resolve) => releases.push(() => resolve(replyFor(req)))) });
    picker.load(LIST);
    const a = picker.choose("@finisher/speech", "b".repeat(64), true);
    const b = picker.choose("@finisher/speech", "c".repeat(64), false);
    // While both wait: silero, a third row, is being checked again (a watch event).
    picker.event({ event: "state", sha256: "a".repeat(64), id: "silero-vad", state: "verifying", received: 2_327_524, bytes: 2_327_524 });
    releases[0]!();
    await a;
    releases[1]!();
    await b;
    const rows = picker.rows();
    expect(rows.every((r) => !r.pending)).toBe(true);
    expect(rows.find((r) => r.sha256 === "b".repeat(64))!.chosen).toBe(true);
    expect(rows.find((r) => r.sha256 === "c".repeat(64))!.chosen).toBe(false);
    // The event that came meanwhile stays: neither reply rolled silero back to its listed state.
    expect(rows.find((r) => r.sha256 === "a".repeat(64))!.state).toBe("checking");
  });

  test("a cancelled download shows the bytes it kept (re-check O5)", () => {
    const stopped = info({ id: "big", state: "failed", received: 0, bytes: 4_000, partialBytes: 1_000, error: { code: "MODEL_DOWNLOAD_FAILED", message: "cancelled", details: { model: "big", reason: "cancelled" } } as never } as Partial<ModelInfo>);
    expect(pickerRows(pickerInit({ models: [stopped] }))[0]).toMatchObject({ state: "notDownloaded", partialBytes: 1_000, progress: 0.25 });
  });
});
