// Every family of fs calls on users' paths runs under the process's limiter for originals (#218):
// one FIFO open blocks a real libuv pool thread under a folder the test names as a mount, the
// limiter marks that mount stuck at the call's deadline, and then each family's call under it
// fails at once (`MEDIA_BUSY`, retryable) without touching the file system, naming no host path
// to a client; elsewhere they run as before; the mount answers again once the FIFO's open returns.
// Families with their own deadlines (asset URLs, font assets, SVG verdicts) are tested in their
// files with a limiter of their own; the probes, svg checks and grants in
// `media-original-fs-callers.test.ts`.
import { execFileSync } from "node:child_process";
import { closeSync, constants, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { open } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { canonicalOrBusy } from "../src/chain/canonical.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { resolveThroughLinks } from "../src/fs-links.ts";
import { mediaWarmReads } from "../src/jobs/kinds/media.look.ts";
import { localJobInputMaterialiser } from "../src/jobs/materialiser.ts";
import { exportDestination, lookDestination } from "../src/media/destination.ts";
import { LinkedFolders } from "../src/media/linked-folders.ts";
import { ORIGINAL_FS, OriginalFs } from "../src/media/original-fs.ts";
import { freeBytes } from "../src/media/space.ts";
import { faceSources } from "../src/media/svg-faces.ts";

const fifoOk = process.platform !== "win32";
let work: string;
let nas: string;
let healthy: string;
let fifo: string;
let control: ControlStore;

async function until(f: () => boolean, ms = 5_000): Promise<void> {
  const end = Date.now() + ms;
  while (!f()) {
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 10));
  }
}

/** A refusal of the limiter for a client: `MEDIA_BUSY`, no host path anywhere in it. */
function clientBusy(e: unknown): void {
  const f = e as FinError;
  expect(f.code).toBe("MEDIA_BUSY");
  expect(JSON.stringify([f.message, f.details, f.fix])).not.toContain(work);
}

async function refusal(p: Promise<unknown>): Promise<unknown> {
  try {
    await p;
  } catch (e) {
    return e;
  }
  throw new Error("it answered");
}

describe.skipIf(!fifoOk)("under a stuck mount", () => {
  beforeAll(async () => {
    work = realpathSync(mkdtempSync(join(tmpdir(), "fin-orig-fam-")));
    nas = join(work, "nas");
    healthy = join(work, "local");
    for (const d of [join(nas, "proj", "workspace"), join(nas, "lib"), join(healthy, "lib"), join(work, "sd")]) mkdirSync(d, { recursive: true });
    control = openControlStore(join(work, "sd"), { serverId: "sid", checkpoint: false });
    fifo = join(nas, "hung.mov");
    execFileSync("mkfifo", [fifo]);
    ORIGINAL_FS.setMounts(() => ["/", nas, healthy]);
    // A call on the mount point (a stat of a share's root, as a linked folder's or a destination's
    // check makes) holds a real pool thread, blocked in `open` on the FIFO, past its deadline: the
    // mount is stuck (a call on a mount point marks that mount).
    void ORIGINAL_FS.call(nas, () => open(fifo, "r"), { deadlineMs: 100, discard: (h) => h.close() }).catch(() => undefined);
    await until(() => ORIGINAL_FS.stuck().some((s) => s.mount === nas));
  });

  afterAll(async () => {
    try {
      closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
    } catch {
      // No reader waits.
    }
    await until(() => !ORIGINAL_FS.stuck().some((s) => s.mount === nas));
    ORIGINAL_FS.setMounts(undefined);
    control.db.close();
    rmSync(work, { recursive: true, force: true });
  });

  test("the chain's canonical paths and the writer's link resolution: MEDIA_BUSY, never a missing component", async () => {
    const busy = await Effect.runPromise(canonicalOrBusy(join(nas, "clip.mov")));
    expect(typeof busy === "object" && busy !== null && "busy" in busy).toBe(true);
    clientBusy((busy as { busy: FinError }).busy);
    expect(await Effect.runPromise(canonicalOrBusy(join(healthy, "lib")))).toBe(join(healthy, "lib"));
    expect(((await refusal(resolveThroughLinks(join(nas, "out", "a.mp4")))) as FinError).code).toBe("MEDIA_BUSY");
  });

  test("export and look destinations, and the free-space measure", async () => {
    clientBusy(await refusal(exportDestination(join(nas, "proj"), null, "export", "t-1080p", false)));
    clientBusy(await refusal(lookDestination(join(nas, "proj"), null)));
    expect(((await refusal(freeBytes(join(nas, "proj")))) as FinError).code).toBe("MEDIA_BUSY");
    expect(await freeBytes(healthy)).toBeGreaterThan(0);
  });

  test("a linked folder's map answers MEDIA_BUSY naming no path", async () => {
    const folders = new LinkedFolders(control.db);
    const exit = await Effect.runPromiseExit(folders.map({ id: "01ARZ3NDEKTSV4RRFFQ69G5FAV", root: join(nas, "lib") }, { kind: "local", id: "local" } as never));
    expect(Exit.isFailure(exit)).toBe(true);
    const failure = Exit.isFailure(exit) ? exit.cause.reasons.find((r) => r._tag === "Fail") : undefined;
    clientBusy((failure as { error: unknown } | undefined)?.error);
  });

  test("a warm worker's read roots leave a stuck library out at once, the others canonical", async () => {
    const t0 = Date.now();
    const reads = await mediaWarmReads({ serverData: join(work, "sd"), projects: { dirOf: () => undefined } as never, libraryRoots: () => [join(nas, "lib"), join(healthy, "lib")] }, { id: "j", kind: "media.look", params: {} } as never);
    expect(Date.now() - t0).toBeLessThan(1_000);
    expect(reads).toEqual([join(healthy, "lib")]);
  });

  test("a face's font file under it is no source, not read", async () => {
    const sha = "a".repeat(64);
    const font = join(nas, "proj", "font.ttf");
    writeFileSync(font, "x");
    const sources = await faceSources([{ family: "F", face: "Regular", sha256: sha } as never], { fonts: { files: [{ sha256: sha, original: { path: font } }] } } as never);
    expect(sources).toEqual([]);
  });

  test("a job's input binding (a native call over many originals) takes a place and a deadline, marking no mount", async () => {
    const originals = new OriginalFs({ budget: 2, deadlines: { batch: 100 }, mounts: () => [] });
    const m = localJobInputMaterialiser({ bind: () => new Promise<string>(() => undefined), canonical: async (p) => [...p], originals });
    const exit = await Effect.runPromiseExit(m.materialise({ id: "j1", kind: "media.look", family: "media", inDir: join(work, "sd"), placement: "local" }, { inputs: { version: 1, inputs: [] } }));
    const failure = Exit.isFailure(exit) ? exit.cause.reasons.find((r) => r._tag === "Fail") : undefined;
    const e = (failure as { error: FinError } | undefined)?.error;
    expect(e?.code).toBe("MEDIA_BUSY");
    expect(e?.details).toEqual({ reason: "stalled", waitedMs: 100 });
    expect(originals.stuck()).toEqual([]);
    expect(originals.running).toBe(1);
  });
});
