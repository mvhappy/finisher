// #543: every chain resolver canonicalises a path through its real path read as bytes. Node's
// string `realpath` reads a raw byte (Linux) as U+FFFD, so a link to `a<0xff>/…` would answer
// `a<U+FFFD>/…`, a sibling, and pass roots that hold the sibling while a reader follows the link
// out of them. Such a path is refused (`INVALID_REQUEST {field, reason: "notUtf8"}`), never used.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, RpcRule } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ChainProjects, resolve, rootsOf } from "../src/chain/resolve.ts";
import { resolveThroughLinks } from "../src/fs-links.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const agent: Principal = { kind: "agent", id: "01agent000000000000000000a", scopes: ["project.read", "project.write"], projects: [A], branches: "*", human: false };
const device = (): Principal => ({ kind: "device", id: "01device00000000000000000a", scopes: ["project.read"], projects: "*", branches: "*", human: true }) as Principal;

let tmp: string;
/** `a<0xff>`: a folder whose name is not UTF-8. */
let raw: Buffer;
/** `a<U+FFFD>`: the folder a lossy `realpath` of `raw` names. */
let sibling: string;
/** A link to `raw`, with a well-formed name. */
let link: string;
let roots: string[] = [];

const deps = (): ChainProjects => ({
  isOpen: () => true,
  dirOf: (id) => (id === A ? join(tmp, "project") : undefined),
  resolveBranch: () => Effect.succeed("main"),
  branches: () => Effect.succeed([]),
  allowedRoots: () => Effect.succeed(roots),
});

const rule = (...names: NonNullable<RpcRule["resolve"]>): RpcRule => ({ scopes: [], resolve: names }) as unknown as RpcRule;
const refusal = (r: RpcRule, payload: unknown): Promise<FinError> => Effect.runPromise(Effect.flip(resolve(r, payload, deps(), { principal: agent })));
const notUtf8 = (field: string) => ({ code: "INVALID_REQUEST", details: { field, reason: "notUtf8" } });

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-chain-utf8-")));
  mkdirSync(join(tmp, "project"));
  raw = Buffer.concat([Buffer.from(join(tmp, "a")), Buffer.from([0xff])]);
  sibling = join(tmp, "a�");
  link = join(tmp, "link");
  roots = [];
});

afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

describe.skipIf(process.platform !== "linux")("a path with no UTF-8 spelling is refused by every resolver (#543)", () => {
  beforeEach(() => {
    mkdirSync(raw);
    mkdirSync(Buffer.concat([raw, Buffer.from("/inner")]));
    mkdirSync(sibling);
    mkdirSync(join(sibling, "inner"));
    symlinkSync(raw, link);
  });

  test("each_path_resolver_refuses_it_by_its_field", async () => {
    const at = join(link, "inner");
    expect(await refusal(rule("createDir"), { dir: join(at, "New") })).toMatchObject(notUtf8("dir"));
    expect(await refusal(rule("openDir"), { dir: at })).toMatchObject(notUtf8("dir"));
    expect(await refusal(rule("probePath"), { projectId: A, path: join(at, "clip.mov") })).toMatchObject(notUtf8("path"));
    expect(await refusal(rule("importDir"), { projectId: A, importDir: at })).toMatchObject(notUtf8("importDir"));
    expect(await refusal(rule("outDir"), { projectId: A, out: at })).toMatchObject(notUtf8("out"));
    expect(await refusal(rule("outFile"), { projectId: A, out: join(at, "film.mp4") })).toMatchObject(notUtf8("out"));
    expect(await refusal(rule("txPaths"), { projectId: A, tx: { ops: [{ op: "asset.add", path: join(at, "clip.mov") }] } })).toMatchObject(notUtf8("tx.ops"));
    expect(await refusal(rule("libraryRoot"), { root: at })).toMatchObject(notUtf8("root"));
    expect(await refusal(rule("folderRoot"), { id: "x", root: at })).toMatchObject(notUtf8("root"));
    expect(await refusal(rule("registryPaths"), { cfg: { path: at } })).toMatchObject(notUtf8("cfg.path"));
    expect(await refusal(rule("registryPaths"), { cfg: {}, root: { kind: "file", path: join(at, "r.json") } })).toMatchObject(notUtf8("root.path"));
  });

  test("a_dangling_link_whose_target_is_not_utf8_is_refused_as_out", async () => {
    const dangling = join(tmp, "project", "dangling.mp4");
    symlinkSync(Buffer.concat([raw, Buffer.from("/new.mp4")]), dangling);
    expect(await refusal(rule("outFile"), { projectId: A, out: dangling })).toMatchObject(notUtf8("out"));
    // The writer's own resolution (no `utf8`) is unchanged.
    expect(await resolveThroughLinks(dangling)).toBe(join(sibling, "new.mp4"));
  });

  test("its_well_formed_sibling_still_resolves", async () => {
    const r = await Effect.runPromise(resolve(rule("probePath"), { projectId: A, path: join(sibling, "inner", "clip.mov") }, deps(), { principal: agent }));
    expect(r.paths).toEqual([join(sibling, "inner", "clip.mov")]);
  });

  test("a_root_with_no_utf8_spelling_is_no_root", async () => {
    roots = [link, sibling];
    expect(await Effect.runPromise(rootsOf(device(), deps()))).toEqual([sibling]);
  });
});
