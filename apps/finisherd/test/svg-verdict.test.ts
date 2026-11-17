// `media.svgVerdict` (6F Task 10, Decision 16): the verdict of an SVG asset's current bytes for a
// client that rasterises SVG itself. A pass is answered only when the check of the asset's
// fingerprint checked exactly the bytes the file holds now (BLAKE3); a miss starts the server's
// own check and answers `checking`; a failed check answers its code. finisherd never parses the
// SVG: it reads and hashes the file.
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { SvgCheckResult } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import type { SvgVerdict } from "../src/media/svg-check.ts";
import { svgVerdict, type SvgVerdictDeps } from "../src/media/svg-verdict.ts";

let dir: string;
beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "fin-svg-verdict-"));
});
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const svg = (fill: string) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32"><rect width="64" height="32" fill="${fill}"/></svg>`;
/** The test's file hash (the server's is BLAKE3 through fin-node; the rule is what is tested). */
const hashOf = (bytes: string | Buffer) => createHash("sha256").update(bytes).digest("hex");
const hash = async (path: string) => hashOf(readFileSync(path));

function pass(blake3: string, fingerprint = "fp1:a"): SvgVerdict {
  const result: SvgCheckResult = { fingerprint, blake3, size: { width: 64, height: 32 }, fonts: [], raster: { width: 4096, height: 2048 }, millis: 3 };
  return { ok: true, result };
}

/** A registry over `assets` of `main`, the project's folder `dir`, and checks over `verdicts`. */
function fixture(assets: Record<string, unknown>, verdicts: Map<string, SvgVerdict>, withChecks = true) {
  const ensured: Array<[string, string]> = [];
  const deps: SvgVerdictDeps = {
    registry: {
      ensure: () => Effect.void,
      resolveBranch: (_p, b) => (b === "main" ? Effect.succeed("main") : Effect.fail(finError("BRANCH_NOT_FOUND", `no branch ${b}`, { branch: b }))),
      snapshot: () => Effect.succeed({ rev: 1, project: { assets } }),
      dirOf: () => dir,
    },
    ...(withChecks
      ? {
          checks: {
            verdict: async (fp) => verdicts.get(fp),
            ensure: async (fp, path) => {
              ensured.push([fp, path]);
            },
          },
        }
      : {}),
    hash,
  };
  return { deps, ensured };
}

const run = (deps: SvgVerdictDeps, asset: string, branch?: string) => Effect.runPromiseExit(svgVerdict(deps, { projectId: P, asset, ...(branch === undefined ? {} : { branch }) }));
const ok = async (deps: SvgVerdictDeps, asset: string) => {
  const exit = await run(deps, asset);
  if (!Exit.isSuccess(exit)) throw new Error(`refused: ${JSON.stringify(exit.cause)}`);
  return exit.value;
};
const err = (deps: SvgVerdictDeps, asset: string): Promise<FinError> => Effect.runPromise(Effect.flip(svgVerdict(deps, { projectId: P, asset })));

describe("media.svgVerdict", () => {
  test("svg_verdict_same_blake3_only", async () => {
    const a = svg("#f00");
    writeFileSync(join(dir, "a.svg"), a);
    writeFileSync(join(dir, "twin.svg"), a);
    const verdicts = new Map<string, SvgVerdict>([["fp1:a", pass(hashOf(a))]]);
    const assets = {
      a1: { id: "a1", kind: "svg", path: "a.svg", fingerprint: "fp1:a" },
      // The same bytes under another fingerprint: a verdict is the check's of its fingerprint only.
      a2: { id: "a2", kind: "svg", path: join(dir, "twin.svg"), fingerprint: "fp1:twin" },
    };
    const { deps, ensured } = fixture(assets, verdicts);
    expect(await ok(deps, "a1")).toEqual({ state: "pass", blake3: hashOf(a), raster: { width: 4096, height: 2048 } });
    expect(ensured).toEqual([]);
    expect(await ok(deps, "a2")).toEqual({ state: "checking", blake3: hashOf(a) });
    expect(ensured).toEqual([["fp1:twin", join(dir, "twin.svg")]]);

    // Other bytes behind the same fingerprint (the fingerprint samples a large file): never the
    // old pass; the file changed since it was checked (`ASSET_CHANGED`, terminal, so a client
    // does not poll a check that cannot start for it).
    const b = svg("#00f");
    writeFileSync(join(dir, "a.svg"), b);
    const changed = await ok(deps, "a1");
    expect(changed).toEqual({ state: "fail", blake3: hashOf(b), code: "ASSET_CHANGED" });
    expect(changed.state).not.toBe("pass");
    writeFileSync(join(dir, "a.svg"), a);
    expect((await ok(deps, "a1")).state).toBe("pass");
  });

  test("svg_verdict_starts_check_on_miss", async () => {
    const c = svg("#0f0");
    writeFileSync(join(dir, "c.svg"), c);
    writeFileSync(join(dir, "bad.svg"), svg("#000"));
    const failed: SvgVerdict = { ok: false, error: { code: "SVG_UNSAFE", message: "no", details: { reason: "the SVG has a script", fingerprint: "fp1:bad" } } };
    const verdicts = new Map<string, SvgVerdict>([["fp1:bad", failed]]);
    const assets = {
      c1: { id: "c1", kind: "svg", path: "c.svg", fingerprint: "fp1:c" },
      bad: { id: "bad", kind: "svg", path: "bad.svg", fingerprint: "fp1:bad" },
      img: { id: "img", kind: "image", path: "c.svg", fingerprint: "fp1:img" },
      gone: { id: "gone", kind: "svg", path: "missing.svg", fingerprint: "fp1:gone" },
    };
    const { deps, ensured } = fixture(assets, verdicts);
    // A miss: the server's own check of the file is started, the client asks again.
    expect(await ok(deps, "c1")).toEqual({ state: "checking", blake3: hashOf(c) });
    expect(ensured).toEqual([["fp1:c", join(dir, "c.svg")]]);
    verdicts.set("fp1:c", pass(hashOf(c), "fp1:c"));
    expect((await ok(deps, "c1")).state).toBe("pass");
    expect(ensured).toHaveLength(1);
    // A failed check answers its code and starts nothing.
    expect(await ok(deps, "bad")).toEqual({ state: "fail", blake3: hashOf(svg("#000")), code: "SVG_UNSAFE" });
    expect(ensured).toHaveLength(1);
    // Refusals: not an SVG, not there, a file that cannot be read (its path kept out), a branch.
    expect((await err(deps, "img")).code).toBe("ASSET_TYPE_UNSUPPORTED");
    expect((await err(deps, "nope")).code).toBe("ASSET_NOT_FOUND");
    const gone = await err(deps, "gone");
    expect([gone.code, (gone.details as { reason?: string }).reason]).toEqual(["ORIGINALS_MISSING", "notFound"]);
    expect(JSON.stringify(gone)).not.toContain(dir);
    expect((await Effect.runPromiseExit(svgVerdict(deps, { projectId: P, asset: "c1", branch: "other" })))._tag).toBe("Failure");
    // A server with no media checks cannot start one: `SVG_UNCHECKED`, not a `checking` forever.
    const none = fixture(assets, new Map(), false);
    expect((await err(none.deps, "c1")).code).toBe("SVG_UNCHECKED");
  });
});
