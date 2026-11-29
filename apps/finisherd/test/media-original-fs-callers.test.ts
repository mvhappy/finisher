// The callers of the shared limiter for originals (#218, readiness audit NODE-10): a look's SVG
// staging (`svg-check.ts` `ensure` → its staging probe) stalled on a dead mount ends at the
// deadline and the next file under that mount fails at once; a media job's read grants
// (`materialiser.ts` `canonicalPaths`, `media.thumbs`' and every media job's) fail `MEDIA_BUSY`
// under a stuck mount instead of dropping the grant; the in-process probes (`asset.probe`'s, the
// proxy, PCM and frame planning's `workerBackedProbe`) run under the process's limiter.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { canonicalPaths } from "../src/jobs/materialiser.ts";
import { ORIGINAL_FS, OriginalFs } from "../src/media/original-fs.ts";
import { mediaProbeWorker, workerBackedProbe } from "../src/media/probe-worker.ts";
import { makeSvgChecks } from "../src/media/svg-check.ts";
import { probeFor } from "../src/probe.ts";
import { finError } from "../src/errors.ts";
import { scrubPath } from "../src/media/proxy.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-orig-callers-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const WIN = process.platform === "win32";
const never = <T>(): Promise<T> => new Promise<T>(() => undefined);
const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>`;

async function until(f: () => boolean, ms = 5_000): Promise<void> {
  const end = Date.now() + ms;
  while (!f()) {
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 10));
  }
}

describe("svg checks", () => {
  test("a look's staging stalled on a dead mount ends unchecked at its deadline; the next file under it fails at once", async () => {
    const mount = join(work, "nas");
    const folder = join(mount, "logos");
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, "a.svg"), svg);
    writeFileSync(join(folder, "b.svg"), svg);
    const originals = new OriginalFs({ budget: 2, deadlines: { meta: 300, read: 300, probe: 300 }, mounts: () => [mount] });
    let staged = 0;
    const checks = makeSvgChecks({ serverData: mkdtempSync(join(work, "sd-")), originals, stage: () => (staged++, never<string>()) });

    const t0 = Date.now();
    const one = await checks.ensure("fp1:a", join(folder, "a.svg"));
    expect(one.kind).toBe("unchecked");
    expect(Date.now() - t0).toBeLessThan(3_000);
    // The folder holding it is stuck (on any mount), not the whole share.
    expect(originals.stuck()).toEqual([{ mount: folder, calls: 1 }]);

    // Neither hashed nor staged: every call under the stuck folder fails at once.
    const t1 = Date.now();
    const two = await checks.ensure("fp1:b", join(folder, "b.svg"));
    expect(two.kind).toBe("unchecked");
    expect(Date.now() - t1).toBeLessThan(250);
    expect(staged).toBe(1);
  });
});

describe("a media job's read grants", () => {
  test("a grant under a stuck mount fails the prepare MEDIA_BUSY; a missing one is left out", async () => {
    const mount = join(work, "share");
    const healthy = join(work, "local");
    mkdirSync(mount, { recursive: true });
    mkdirSync(healthy, { recursive: true });
    writeFileSync(join(healthy, "ok.mov"), "x");
    // Windows has no mount table, so both folders are in the system drive's lane there (lanes are
    // shares and other drives): room for a stuck call and a healthy one in it. Elsewhere the share
    // has a lane of its own, and a budget of 2 fills it with the one stuck call.
    const originals = new OriginalFs({ budget: WIN ? 4 : 2, deadlines: { meta: 100 }, mounts: () => [mount, healthy] });
    // A call on the share's mount point marks the share; on Windows, where the folder is no mount,
    // a call on a file in it marks it (the folder holding the file).
    void originals.call(WIN ? join(mount, "held.mov") : mount, never).catch(() => undefined);
    await until(() => originals.stuck().length === 1);

    const e = (await canonicalPaths([join(healthy, "ok.mov"), join(mount, "clip.mov")], originals).catch((x: unknown) => x)) as FinError;
    expect(e.code).toBe("MEDIA_BUSY");
    expect(e.details).toMatchObject({ reason: "stalled", mount });
    expect(await canonicalPaths([join(healthy, "ok.mov"), join(healthy, "gone.mov"), "relative.mov"], originals)).toEqual([join(healthy, "ok.mov")]);
  });
});

describe("in-process probes", () => {
  const LOCAL = { kind: "local", id: "local", human: true, projects: "*", scopes: [] } as unknown as Principal;
  const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;

  test("run under the process's limiter: a file whose place is stuck is refused without a native call", async () => {
    const file = join(work, "stuck.mov");
    writeFileSync(file, "x");
    // The process's limiter takes the file's place (its mount, or on the root file system the path itself) as stuck.
    void ORIGINAL_FS.call(file, never, { deadlineMs: 50 }).catch(() => undefined);
    await until(() => ORIGINAL_FS.stuck().some((s) => s.mount === ORIGINAL_FS.placeOf(file)));

    let based = 0;
    const planning = workerBackedProbe(mediaProbeWorker({ engine: () => undefined }), async () => (based++, "{}"));
    const e = (await planning(file).catch((x: unknown) => x)) as FinError;
    expect(e.code).toBe("MEDIA_BUSY");
    expect(based).toBe(0);

    const exit = await Effect.runPromiseExit(probeFor(LOCAL, projects, undefined, file));
    expect(Exit.isFailure(exit) && JSON.stringify(exit.cause)).toContain("MEDIA_BUSY");
  });
});

describe("a client's error", () => {
  test("names neither the original's path nor its mount (#212), as `scrubPath` hides the path", () => {
    const path = "/mnt/nas/clips/a.mov";
    const e = finError("MEDIA_BUSY", "the volume holding the file is not answering: no answer in 10000 ms (/mnt/nas)", { reason: "stalled", path, mount: "/mnt/nas", waitedMs: 10000 }, "check /mnt/nas");
    const out = scrubPath(e, path, "a1");
    expect(out.code).toBe("MEDIA_BUSY");
    expect(out.details).toEqual({ reason: "stalled", waitedMs: 10000, asset: "a1" });
    expect(JSON.stringify([out.message, out.details, out.fix])).not.toContain("/mnt/nas");
  });
});
