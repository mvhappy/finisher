// Remote ingest, Task 1: the `server.ingest` setting (Owner decision 3: free-disk headroom
// only; Decision 4: 48 hours idle, 30 days absolute): its defaults, its check, and a hand-edited
// invalid section being ignored with a warning.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { INGEST_DEFAULTS } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { checkSetting, readServerSettings } from "../../src/net/server-settings.ts";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "finisherd-ingest-settings-"));
  mkdirSync(dir, { recursive: true });
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const write = (server: unknown) => writeFileSync(join(dir, "settings.json"), JSON.stringify({ server }));

describe("server.ingest", () => {
  test("settings_defaults (headroom max(10 GiB, 5 %), idle 48 h, absolute 30 d, 16 MiB chunks)", () => {
    const s = readServerSettings(dir).ingest;
    expect(s).toEqual({ reserveBytes: 10 * 2 ** 30, reservePercent: 5, idleHours: 48, maxAgeDays: 30, chunkBytes: 16 << 20 });
    expect(s).toEqual(INGEST_DEFAULTS);
    expect(readServerSettings(dir).invalid).toEqual([]);
  });

  test("a stored section overrides field by field and keeps the other defaults", () => {
    write({ ingest: { idleHours: 6, reservePercent: 10 } });
    const s = readServerSettings(dir);
    expect(s.ingest).toEqual({ ...INGEST_DEFAULTS, idleHours: 6, reservePercent: 10 });
    expect(s.invalid).toEqual([]);
  });

  test("checkSetting stores the value as sent and refuses what does not fit", () => {
    expect(checkSetting("server.ingest", { chunkBytes: 1 << 20 })).toEqual({ chunkBytes: 1 << 20 });
    for (const bad of [{ chunkBytes: 100 }, { chunkBytes: 65 << 20 }, { idleHours: 0 }, { maxAgeDays: -1 }, { reservePercent: 120 }, { reserveBytes: -5 }, { nope: 1 }, "x", null, []]) {
      expect(() => checkSetting("server.ingest", bad), JSON.stringify(bad)).toThrowError(expect.objectContaining({ code: "SETTINGS_INVALID" }));
    }
  });

  test("an invalid hand-edited section is ignored and named in `invalid`", () => {
    write({ ingest: { idleHours: 0 } });
    const s = readServerSettings(dir);
    expect(s.ingest).toEqual(INGEST_DEFAULTS);
    expect(s.invalid).toEqual([{ key: "server.ingest", code: "SETTINGS_INVALID" }]);
  });
});
