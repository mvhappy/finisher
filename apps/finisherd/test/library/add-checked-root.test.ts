// #542: `library.add` adds exactly the root the chain checked. The chain's `libraryRoot` resolver
// hands the handler the canonical folder it checked; the registry still resolves it through
// fin-node (a network share's form), and refuses the add when fin-node now resolves it
// elsewhere, so a link put in place between the check and the add cannot register a folder no
// check saw (and start a scan of it, and join a device's roots).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, LibraryAddRequest } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { issueChallenge } from "../../src/auth/challenges.ts";
import { withChain } from "../../src/chain/chain.ts";
import { Connections } from "../../src/connections.ts";
import type { Audit } from "../../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import { toFinError } from "../../src/errors.ts";
import { addLibrary } from "../../src/library/admin.ts";
import { type Actor, finNodeRootTools, type NewLibrary, Registry, type RootTools, sameRealRoot } from "../../src/library/registry.ts";
import type { LibraryService } from "../../src/library/service.ts";
import { CONSOLE } from "../../src/principal.ts";

const WIN = process.platform === "win32";
const by: Actor = { kind: "local", id: "console" };

let tmp: string;
let store: ControlStore;
let registry: Registry;
/** Runs inside fin-node's resolution, after the chain's check: the race of #542. */
let between: () => void = () => undefined;

beforeEach(() => {
  tmp = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-library-checked-")));
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  mkdirSync(join(tmp, "libs"));
  store = openControlStore(serverData, { serverId: "sid", checkpoint: false });
  const tools: RootTools = {
    ...finNodeRootTools,
    canonicalRoot: (path, sd, timeoutMs) => {
      between();
      return finNodeRootTools.canonicalRoot(path, sd, timeoutMs);
    },
  };
  registry = new Registry(store, { serverData, tools });
});

afterEach(async () => {
  between = () => undefined;
  await store.close();
  rmSync(tmp, { recursive: true, force: true });
});

/** `library.add` through the chain, its handler the real `addLibrary` on a service with nothing else to start. */
function chained() {
  const connections = new Connections("socket", () => "/sd/run/fin.sock");
  connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
  connections.get(1)!.principal = CONSOLE;
  const svc = { registry, attach: async () => undefined, submitScan: async () => undefined, usage: { touch: () => undefined }, view: (r: unknown) => r } as unknown as LibraryService;
  const handlers = {
    "library.add": ({ challenge: _c, ...input }: LibraryAddRequest) => Effect.tryPromise({ try: () => addLibrary(svc, input as NewLibrary, by), catch: toFinError }),
  };
  const audit = { append: () => undefined } as unknown as Audit;
  const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };
  const chain = withChain(handlers, { connections, projects, audit } as never) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
  return (root: string) => chain["library.add"]!({ root, challenge: issueChallenge(connections.get(1)!).code }, { client: { id: 1 }, headers: {} });
}

describe("library.add adds the root the chain checked (#542)", () => {
  test.skipIf(WIN)("a_link_retargeted_after_the_check_does_not_move_the_library", async () => {
    const inside = join(tmp, "libs", "inside");
    const outside = join(tmp, "outside");
    mkdirSync(inside);
    mkdirSync(outside);
    const link = join(tmp, "libs", "in");
    symlinkSync(inside, link);
    between = () => {
      rmSync(link);
      symlinkSync(outside, link);
    };
    const added = (await Effect.runPromise(chained()(link))) as { library: { root: string } };
    expect(added.library.root).toBe(inside);
    expect(registry.list().map((l) => l.root)).toEqual([inside]);
  });

  test.skipIf(WIN)("a_checked_root_that_resolves_elsewhere_by_the_add_is_refused", async () => {
    const inside = join(tmp, "libs", "inside");
    const outside = join(tmp, "outside");
    mkdirSync(inside);
    mkdirSync(outside);
    // Between the check and the add, the checked folder itself becomes a link out.
    between = () => {
      rmSync(inside, { recursive: true });
      symlinkSync(outside, inside);
    };
    const e = await Effect.runPromise(Effect.flip(chained()(inside)));
    expect(e).toMatchObject({ code: "LIBRARY_ROOT_INVALID", details: { reason: "notCanonical" } });
    expect(registry.list()).toEqual([]);
  });

  test.skipIf(WIN)("an_add_of_a_root_that_is_not_canonical_is_refused_by_default", async () => {
    const real = join(tmp, "libs", "real");
    mkdirSync(real);
    const link = join(tmp, "libs", "via");
    symlinkSync(real, link);
    // What the chain hands on is canonical; anything else changed after the check.
    const e = await Effect.runPromise(Effect.flip(registry.add({ root: link }, by)));
    expect(e).toMatchObject({ code: "LIBRARY_ROOT_INVALID", details: { reason: "notCanonical" } });
    expect(registry.list()).toEqual([]);
    // A test's root in any spelling opts out: the registry canonicalises it.
    expect((await Effect.runPromise(registry.add({ root: link }, by, { canonicalise: true }))).root).toBe(real);
  });
});

// Review round 2: libuv's realpath spells a Windows drive letter either way; the compare does not
// refuse a root over that alone, and refuses anything else.
test("the_checked_compare_ignores_only_a_windows_drive_letters_case", () => {
  expect(sameRealRoot("c:\\Media\\Lib", "C:\\Media\\Lib", true)).toBe(true);
  expect(sameRealRoot("C:\\Media\\Lib", "C:\\media\\Lib", true)).toBe(false);
  expect(sameRealRoot("C:\\Media\\Lib", "D:\\Media\\Lib", true)).toBe(false);
  expect(sameRealRoot("c:/x", "C:/x", false)).toBe(false);
  expect(sameRealRoot("/a/b", "/a/b", false)).toBe(true);
});
