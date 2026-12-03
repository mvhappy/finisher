// Where a file command reads and writes for a paired device (8L Task 7 review round 1):
// - an export's `out` is checked by the chain against the device's allowed roots before any
//   job, as `media.render`'s `out` is (`outFile`): `PATH_NOT_ALLOWED` outside them;
// - an import's `from` routes as `asset.probe` routes a path (`probe.ts` `routeOf`): a catalogued
//   library file its device reaches (`library.read`) is read through its library's root even
//   outside the device's ordinary roots, an offline or placeholder-only one is refused as the
//   probe refuses it; the file is then staged and measured as any import's.
import { lstatSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, Scope } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { type ChainDeps, withChain } from "../src/chain/chain.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { Connections } from "../src/connections.ts";
import type { Audit } from "../src/control/audit.ts";
import type { CataloguedFile } from "../src/library/reach.ts";
import { exportTarget } from "../src/plugins/files/export.ts";
import { fileHandlers } from "../src/plugins/files/rpc.ts";
import { measureFileInput, resolveFileSource } from "../src/plugins/files/input.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const SRT = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";
const SCOPES: Scope[] = ["server.read", "project.read", "project.write", "jobs.read", "jobs.submit", "library.read"];
// A paired device: every project, but only the server's allowed roots (5B Decision 32).
const device = (scopes: Scope[] = SCOPES): Principal => ({ kind: "device", id: "01device0000000000000000a", scopes, projects: "*", branches: "*", human: true });

let tmp: string;
let project: string;
let inside: string;
let outside: string;
let catalogued: string;
let offline: string;
let placeholder: string;
let plain: string;

const row = (path: string, o: Partial<CataloguedFile> = {}): CataloguedFile =>
  ({ library: "lib1", root: join(tmp, "catalogue"), fileId: 1, rel: path.slice(join(tmp, "catalogue").length + 1), display: path, expect: expectOf(path), hydrate: false, state: "local", offline: false, ...o }) as unknown as CataloguedFile;

/** What the catalogue recorded of `path` as it is now (`Expect`: its size and mtime in ns). */
const expectOf = (path: string) => {
  const st = lstatSync(path, { bigint: true });
  return { size: Number(st.size), mtimeNs: String(st.mtimeNs) };
};

const rows = (): Record<string, CataloguedFile> => ({
  [catalogued]: row(catalogued),
  [offline]: row(offline, { offline: true }),
  [placeholder]: row(placeholder, { state: "cloudOnly" } as never),
});

const projects = (libraryFile: (path: string) => CataloguedFile | undefined = (path) => rows()[path]): ChainProjects => ({
  isOpen: (id) => id === P,
  dirOf: (id) => (id === P ? project : undefined),
  resolveBranch: (_p, ref) => Effect.succeed(ref),
  branches: () => Effect.succeed([{ id: "main", author: "user" }]),
  // The device's roots: the project's folder alone; the catalogue is reached through its row.
  allowedRoots: () => Effect.succeed([project]),
  libraryFile: (path) => Effect.succeed(libraryFile(path)),
});

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-file-sources-")));
  project = join(tmp, "film");
  inside = join(project, "exports");
  outside = join(tmp, "elsewhere");
  for (const d of [inside, outside, join(tmp, "catalogue")]) mkdirSync(d, { recursive: true });
  writeFileSync(join(project, "finisher.project.json"), JSON.stringify({ id: P, name: "n", schemaVersion: 1 }));
  catalogued = join(tmp, "catalogue", "take.srt");
  offline = join(tmp, "catalogue", "away.srt");
  placeholder = join(tmp, "catalogue", "cloud.srt");
  plain = join(tmp, "plain.srt");
  for (const f of [catalogued, offline, placeholder, plain, join(project, "subs.srt")]) writeFileSync(f, SRT);
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

const failure = (exit: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isSuccess(exit) ? undefined : (Exit.findErrorOption(exit) as { value?: FinError }).value);

describe("an export's out for a paired device", () => {
  function harness(principal: Principal) {
    const reached: unknown[] = [];
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(1)!.principal = principal;
    const deps: ChainDeps = {
      connections,
      projects: projects(),
      audit: { append: () => undefined } as unknown as Audit,
      pluginCommands: { writes: () => Effect.succeed(false) },
    };
    const run = (payload: unknown) => (Effect.sync(() => (reached.push(payload), { direction: "export", files: [] })) as Effect.Effect<unknown, FinError>);
    const chained = withChain({ "plugin.file.run": run }, deps) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    const call = (payload: unknown) => Effect.runPromiseExit(chained["plugin.file.run"]!(payload, { client: { id: 1 }, headers: {} }));
    return { reached, call };
  }
  const exportTo = (out: string) => ({ projectId: P, name: "plugin:@acme/tools/export-edl", args: {}, out });

  test("device_export_out_outside_roots_refused: PATH_NOT_ALLOWED before any job; inside the roots (absolute or relative) it reaches the handler", async () => {
    const h = harness(device());
    expect(failure(await h.call(exportTo(outside)))).toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(failure(await h.call(exportTo(join(outside, "new", "deeper"))))).toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(h.reached).toHaveLength(0);
    expect(Exit.isSuccess(await h.call(exportTo(inside)))).toBe(true);
    expect(Exit.isSuccess(await h.call(exportTo("exports/not-made-yet")))).toBe(true);
    // No `out`: the default folder, nothing to check.
    expect(Exit.isSuccess(await h.call({ projectId: P, name: "plugin:@acme/tools/export-edl", args: {} }))).toBe(true);
    expect(h.reached).toHaveLength(3);
  });

  test("a person (local) is not confined", async () => {
    const h = harness({ kind: "local", id: "local", scopes: SCOPES, projects: "*", branches: "*", human: true } as Principal);
    expect(Exit.isSuccess(await h.call(exportTo(outside)))).toBe(true);
  });

  test("naming an out takes project.write, as media.look's out does", async () => {
    const h = harness(device(SCOPES.filter((s) => s !== "project.write")));
    expect(failure(await h.call(exportTo(inside)))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(Exit.isSuccess(await h.call({ projectId: P, name: "plugin:@acme/tools/export-edl", args: {} }))).toBe(true);
  });
});

describe("an import's from for a paired device", () => {
  const source = (principal: Principal, path: string) => resolveFileSource({ principal, projects: projects(), projectId: P, projectDir: project, path });

  test("device_import_catalogued_library_file: a reachable catalogued file outside the device's roots is read through its library, staged and measured as any import's", async () => {
    const s = await Effect.runPromise(source(device(), catalogued));
    expect(s).toEqual({ root: join(tmp, "catalogue"), path: catalogued, expect: { size: SRT.length } });
    const input = await Effect.runPromise(measureFileInput(s, ["application/x-subrip"]));
    expect(input).toMatchObject({ name: "take.srt", mediaType: "application/x-subrip", bytes: SRT.length });
    // A file inside the roots is as before, and one outside both is refused.
    expect(await Effect.runPromise(source(device(), join(project, "subs.srt")))).toEqual({ root: project, path: join(project, "subs.srt") });
    expect(failure(await Effect.runPromiseExit(source(device(), plain)))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "outsideRoots" } });
  });

  test("device_import_catalogued_needs_library_reach: without library.read the row does not count", async () => {
    expect(failure(await Effect.runPromiseExit(source(device(SCOPES.filter((s) => s !== "library.read")), catalogued)))).toMatchObject({ code: "PATH_NOT_ALLOWED" });
  });

  test("device_import_offline_catalogued_refused_as_probe_refuses: LIBRARY_OFFLINE, and a placeholder with no hydration FILE_CLOUD_ONLY", async () => {
    expect(failure(await Effect.runPromiseExit(source(device(), offline)))).toMatchObject({ code: "LIBRARY_OFFLINE", details: { library: "lib1" } });
    expect(failure(await Effect.runPromiseExit(source(device(), placeholder)))).toMatchObject({ code: "FILE_CLOUD_ONLY" });
  });
});

describe("a catalogued import is held to its row (review round 2)", () => {
  const fresh = (name: string) => {
    const path = join(tmp, "catalogue", name);
    writeFileSync(path, SRT);
    return path;
  };
  const via = (row: CataloguedFile, path: string) => resolveFileSource({ principal: device(), projects: projects((p) => (p === path ? row : undefined)), projectId: P, projectDir: project, path });

  test("catalogued_import_replaced_file_is_FILE_CHANGED: another size or another mtime at the same path is refused before any job, as the opener refuses it", async () => {
    const path = fresh("replaced.srt");
    const row = row_(path);
    expect(await Effect.runPromise(via(row, path))).toEqual({ root: join(tmp, "catalogue"), path, expect: { size: SRT.length } });
    // The same size, another mtime: the catalogue's `expect` no longer holds.
    utimesSync(path, new Date(1_000_000), new Date(1_000_000));
    expect(failure(await Effect.runPromiseExit(via(row, path)))).toMatchObject({ code: "FILE_CHANGED" });
    // Another size.
    const path2 = fresh("grown.srt");
    const row2 = row_(path2);
    writeFileSync(path2, SRT + "2\n00:00:01,000 --> 00:00:02,000\nmore\n");
    expect(failure(await Effect.runPromiseExit(via(row2, path2)))).toMatchObject({ code: "FILE_CHANGED" });
  });

  test("catalogued_import_measured_bytes_are_the_rows: a file that grew between the row check and the open is FILE_CHANGED at the measure", async () => {
    const path = fresh("racy.srt");
    const s = await Effect.runPromise(via(row_(path), path));
    writeFileSync(path, SRT + "tail\n");
    expect(failure(await Effect.runPromiseExit(measureFileInput(s, ["application/x-subrip"])))).toMatchObject({ code: "FILE_CHANGED" });
    // An unchanged one measures as before.
    const ok = fresh("same.srt");
    const input = await Effect.runPromise(measureFileInput(await Effect.runPromise(via(row_(ok), ok)), ["application/x-subrip"]));
    expect(input.bytes).toBe(SRT.length);
  });
});

const row_ = (path: string) => row(path);

describe("an export's destination for a paired device (review round 2)", () => {
  test("device_export_default_destination_outside_roots_refused: the owner linked the workspace outside the device's roots; omitting out does not get round the check, nothing is made", async () => {
    const proj = join(tmp, "linked-film");
    const away = join(tmp, "away-workspace");
    mkdirSync(proj, { recursive: true });
    mkdirSync(away, { recursive: true });
    writeFileSync(join(proj, "finisher.project.json"), JSON.stringify({ id: P, name: "n", schemaVersion: 1 }));
    symlinkSync(away, join(proj, "workspace"), process.platform === "win32" ? "junction" : "dir");
    const request = { principal: device(), projectDir: proj, pluginId: "@acme/tools", protect: [] as string[] };
    // A device: its allowed roots are the project's folder; the default folder resolves outside them.
    expect(failure(await Effect.runPromiseExit(exportTarget({ ...request, roots: [proj] })))).toMatchObject({ code: "PATH_NOT_ALLOWED" });
    // An out inside the project's folder is inside the roots, the workspace link or not.
    expect(await Effect.runPromise(exportTarget({ ...request, roots: [proj], out: "exports" }))).toMatchObject({ parts: ["exports"] });
    // The owner's person (no roots) is as before; a device with the folder among its roots too.
    expect((await Effect.runPromise(exportTarget(request))).abs).toBe(join(away, "shared", "exports", "tools"));
    expect((await Effect.runPromise(exportTarget({ ...request, roots: [proj, away] }))).abs).toBe(join(away, "shared", "exports", "tools"));
    // A device's destination inside its roots: ok, as names of the project.
    const plainDevice = await Effect.runPromise(exportTarget({ ...request, projectDir: project, roots: [project] }));
    expect(plainDevice.parts).toEqual(["workspace", "shared", "exports", "tools"]);
    expect(await Effect.runPromise(exportTarget({ ...request, projectDir: project, roots: [project], out: "exports/mine" }))).toMatchObject({ parts: ["exports", "mine"] });
    expect(failure(await Effect.runPromiseExit(exportTarget({ ...request, projectDir: project, roots: [project], out: outside })))).toMatchObject({ code: "PATH_NOT_ALLOWED" });
  });
});

describe("plugin.file.run hands the runner the caller's roots (review round 2)", () => {
  const entry = { info: { name: "plugin:@acme/tools/export-edl" }, row: { id: "@acme/tools", version: "1.0.0" }, grants: [], command: { name: "export-edl", direction: "export" }, args: { validate: () => ({ ok: true }) } };
  function handlers() {
    const seen: Array<{ roots?: ReadonlyArray<string> }> = [];
    const service = {
      registry: { resolve: () => Effect.succeed(entry), list: () => Effect.succeed({ digest: "d", commands: [] }) },
      runner: { runExport: (_p: Principal, r: { roots?: ReadonlyArray<string> }) => (seen.push(r), Effect.succeed({ files: [] })) },
      bindCaller() {},
    };
    const h = fileHandlers({ service: service as never, projects: projects(), chained: () => ({}), platformOf: () => "macos", guard: (_t, e) => e });
    const call = (principal: Principal) => Effect.runPromise(h["plugin.file.run"]({ projectId: P, name: entry.info.name, args: {} } as never, { client: { id: 1 }, headers: {}, guard: { denyBranches: [] }, principal, facts: {} }) as Effect.Effect<unknown, FinError>);
    return { seen, call };
  }

  test("a device's export is run with its allowed roots; a person's and the server's own with none", async () => {
    const h = handlers();
    await h.call(device());
    await h.call({ kind: "local", id: "local", scopes: SCOPES, projects: "*", branches: "*", human: true } as Principal);
    expect(h.seen.map((r) => r.roots)).toEqual([[project], undefined]);
  });
});
