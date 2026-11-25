// `assetLimits` for a catalogued library file (#668, from #502): its catalogue row's size is
// checked before the library's opener opens (and may hydrate) anything.
import type { Principal } from "@finisher/contracts";
import { Effect } from "effect";
import { expect, test, vi } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import type { CataloguedFile } from "../src/library/reach.ts";

const opened = vi.hoisted(() => ({ n: 0 }));
vi.mock("@finisher/fin-node", async (original) => ({
  ...(await original<typeof import("@finisher/fin-node")>()),
  libraryProbeFile: async () => {
    opened.n++;
    return JSON.stringify({ kind: "media", size: 1, fingerprint: "fp" });
  },
}));
const { assetLimits, probeFor } = await import("../src/probe.ts");

const principal: Principal = { kind: "agent", id: "a1", scopes: ["library.read", "project.read"], projects: [], branches: "*", human: false };
const rowOf = (size: number, name = "big.mp4"): CataloguedFile =>
  ({ library: "lib1", root: "/lib", fileId: "f1", rel: name, display: name, expect: { size, mtimeNs: "1" }, hydrate: true, state: "cloudOnly", offline: false }) as unknown as CataloguedFile;
const depsOf = (row: CataloguedFile): ChainProjects =>
  ({ isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.die("unused"), branches: () => Effect.succeed([]), libraryFile: () => Effect.succeed(row) }) as unknown as ChainProjects;
/** As `asset.probe` links a file: the limits, then the probe. */
const link = (row: CataloguedFile, name = "big.mp4") => Effect.andThen(assetLimits(principal, depsOf(row), undefined, `/lib/${name}`), Effect.suspend(() => probeFor(principal, depsOf(row), undefined, `/lib/${name}`)));

test("a catalogued file whose row is over the largest asset limit is ASSET_TOO_LARGE before its opener runs", async () => {
  opened.n = 0;
  const e = await Effect.runPromise(Effect.flip(link(rowOf(2 ** 31 + 1))));
  expect(e.code).toBe("ASSET_TOO_LARGE");
  expect(e.details).toMatchObject({ path: "/lib/big.mp4", size: 2 ** 31 + 1, max: 2 ** 31, reason: "catalogued" });
  expect(opened.n).toBe(0);
});

test("a catalogued file within the limit is opened by its catalogue's opener", async () => {
  opened.n = 0;
  await Effect.runPromise(link(rowOf(2 ** 31)));
  expect(opened.n).toBe(1);
});

// #732: the extension names the limit of a kind the catalogue row does not record.
const MIB = 2 ** 20;
test.each(["a.svg", "a.svgz", "a.lottie", "a.json", "A.SVG"])("a catalogued 20 MiB %s is ASSET_TOO_LARGE with the 16 MiB limit before its opener runs", async (name) => {
  opened.n = 0;
  const e = await Effect.runPromise(Effect.flip(link(rowOf(20 * MIB, name), name)));
  expect(e.code).toBe("ASSET_TOO_LARGE");
  expect(e.details).toMatchObject({ path: `/lib/${name}`, size: 20 * MIB, max: 16 * MIB, reason: "catalogued" });
  expect(typeof (e.details as { kind?: unknown }).kind).toBe("string");
  expect(opened.n).toBe(0);
});

test("a catalogued 20 MiB .mp4 is opened (media limit 2 GiB)", async () => {
  opened.n = 0;
  await Effect.runPromise(link(rowOf(20 * MIB, "a.mp4"), "a.mp4"));
  expect(opened.n).toBe(1);
});

test("a catalogued 16 MiB .svg is opened", async () => {
  opened.n = 0;
  await Effect.runPromise(link(rowOf(16 * MIB, "a.svg"), "a.svg"));
  expect(opened.n).toBe(1);
});
