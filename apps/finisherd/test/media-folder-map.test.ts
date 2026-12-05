// `media.folder.map {id, root}` on the wire (arch D40, plan arch-schema9 Task 7.3): the owner
// maps a linked folder, by the id the records name it with, to a folder on this server. Gated as
// `library.add` is: `library.admin` (human-only, with the console's challenge code) and the root
// checked against a device's roots (`libraryRoot`; the device side is `device-roots.test.ts`).
// The row logic itself is `media-roots.test.ts`'.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, FinRpcs, HUMAN_ONLY, type MediaFolderMapRequest, RPC_SCOPES } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { RPC_ONLY } from "../src/agent/command-of.ts";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { issueChallenge } from "../src/auth/challenges.ts";
import { withChain } from "../src/chain/chain.ts";
import { Connections } from "../src/connections.ts";
import type { Audit } from "../src/control/audit.ts";
import { openControlStore } from "../src/control/db.ts";
import { LinkedFolders, mediaFolderMap } from "../src/media/linked-folders.ts";
import { CONSOLE } from "../src/principal.ts";
import { AgentServer } from "./support/agent-server.ts";
import { confirmed, connectProved, type Exit, ok, type RunningServer, startServer } from "./support/ndjson-client.ts";
import { person } from "./support/person.ts";

// A hook after the handler's `stat` (the optional point of the second review of batch 2): a
// folder removed right after it was checked. Unset, `stat` is the real one.
const afterStat = vi.hoisted(() => ({ hook: undefined as ((path: string) => void) | undefined }));
vi.mock("node:fs/promises", async (importOriginal) => {
  const real = await importOriginal<typeof import("node:fs/promises")>();
  const stat = (async (...args: Parameters<typeof real.stat>) => {
    const st = await real.stat(...args);
    afterStat.hook?.(String(args[0]));
    return st;
  }) as typeof real.stat;
  return { ...real, stat, default: { ...real, stat } };
});

let tmp: string;
let serverData: string;
let server: RunningServer | AgentServer | undefined;

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-folder-map-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  afterStat.hook = undefined;
  await server?.stop();
  server = undefined;
  vi.unstubAllEnvs();
  rmSync(tmp, { recursive: true, force: true });
});

const WIN = process.platform === "win32";

/**
 * A fresh server in this process: these tests check `media.folder.map` against a server, not the
 * server's process, and a spawned one costs ~1 CPU-s to load the server graph per test. The
 * `stat` hook above is unset while a server runs. On Windows it is spawned: a server there takes native state the process keeps after its stop
 * (the ACL broker's handles, the token's and threads' DACLs).
 */
async function start(): Promise<RunningServer | AgentServer> {
  if (WIN) return (server = await startServer(serverData));
  const s = new AgentServer(serverData);
  s.quietStdout = true;
  server = s;
  await s.start();
  return s;
}
const ID = "01JF0000000000000000000007";
const failed = (e: Exit) => (e.ok ? undefined : e.error);

describe("media.folder.map's rule", () => {
  test("library_admin_human_only_root_checked_as_library_adds", () => {
    expect(FinRpcs.requests.has("media.folder.map")).toBe(true);
    // Its own resolver (`folderRoot`): checked as `library.add`'s root, and handed on canonical.
    expect(RPC_SCOPES["media.folder.map"]).toEqual({ ...RPC_SCOPES["library.add"], resolve: ["folderRoot"] });
    expect(RPC_SCOPES["media.folder.map"]).toMatchObject({ scopes: ["library.admin"], resolve: ["folderRoot"] });
    expect(HUMAN_ONLY.has("library.admin")).toBe(true);
    // No `fin` command names it (a person's call, as `library.add`).
    expect(RPC_ONLY.has("media.folder.map")).toBe(true);
  });
});

describe("media.folder.map on a running server", () => {
  test("the console maps and remaps; a bad id or a missing folder is refused; fin is refused", { timeout: 120_000 }, async () => {
    server = await start();
    const shoot = join(tmp, "shoot");
    const moved = join(tmp, "moved");
    mkdirSync(shoot);
    mkdirSync(moved);
    writeFileSync(join(tmp, "file.mov"), "x");

    // `fin` (a `local` principal) never holds `library.admin`.
    const local = await connectProved(server);
    expect(failed(await local.call("media.folder.map", { id: ID, root: shoot }))?.code).toBe("HUMAN_ONLY");
    await local.close();

    const owner = await connectProved(server, "console");
    // Without the challenge code: asked for it, nothing mapped.
    expect(failed(await owner.call("media.folder.map", { id: ID, root: shoot }))?.code).toBe("CONFIRMATION_REQUIRED");
    // Accepted: the id kept lower-case, the root canonical (`rootPath` on the wire, #571);
    // mapping it again moves it.
    expect(ok(await confirmed(owner, "media.folder.map", { id: ID, root: shoot }))).toEqual({ folder: { id: ID.toLowerCase(), rootPath: shoot } });
    expect(ok(await confirmed(owner, "media.folder.map", { id: ID.toLowerCase(), root: join(moved, ".") }))).toEqual({ folder: { id: ID.toLowerCase(), rootPath: moved } });
    for (const [payload, field, reason] of [
      [{ id: "not-a-ulid", root: shoot }, "id", "notUlid"],
      [{ id: ID, root: join(tmp, "missing") }, "root", "notFound"],
      [{ id: ID, root: join(tmp, "file.mov") }, "root", "notDirectory"],
      [{ id: ID, root: "relative/dir" }, "root", "relative"],
      // A Windows form is not absolute on POSIX: never resolved against the server's cwd.
      ...(WIN ? [] : ([[{ id: ID, root: "C:/shoot" }, "root", "relative"]] as const)),
    ] as const) {
      expect(failed(await confirmed(owner, "media.folder.map", payload)), `${field} ${reason}`).toMatchObject({ code: "INVALID_REQUEST", details: { field, reason } });
    }
    await owner.close();
  });

  // #641: the owner's verb (`finisherd folder map <id> <dir>`, as `library add`): a terminal and
  // a `y`; each map or move is audited by the folder's id alone, never its root.
  test("the_console_verb_maps_and_moves_and_each_is_audited", { timeout: 120_000 }, async () => {
    server = await start();
    const shoot = join(tmp, "shoot");
    const moved = join(tmp, "moved");
    mkdirSync(shoot);
    mkdirSync(moved);
    const finisherd = async (argv: string[], prompt: Prompt = person()) => {
      let out = "";
      let err = "";
      const code = await runConsole([...argv, "--server-data", serverData], { prompt, output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) } });
      return { code, out, err };
    };
    const notATerminal: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };
    const owner = await connectProved(server, "console");
    const audited = async () => ok<{ entries: Array<{ principalKind: string; outcome: string; details: Record<string, unknown> }> }>(await owner.call("auth.audit.list", { kind: "media.folder.map" })).entries;
    // Usage errors before the terminal is asked; no terminal, or a no, maps nothing.
    for (const argv of [["folder"], ["folder", "move"], ["folder", "map"], ["folder", "map", ID], ["folder", "map", ID, shoot, "extra"], ["folder", "map", ID, shoot, "--bogus"]]) {
      expect((await finisherd(argv)).code, argv.join(" ")).toBe(2);
    }
    const refused = await finisherd(["folder", "map", ID, shoot], notATerminal);
    expect(refused.code).toBe(7);
    expect(refused.err).toMatch(/^finisherd: CONSOLE_NEEDS_TTY: /);
    expect((await finisherd(["folder", "map", ID, shoot], person("n"))).code).toBe(7);
    expect(await audited()).toEqual([]);
    const p = person();
    const first = await finisherd(["folder", "map", ID, shoot], p);
    expect(first.code, first.err).toBe(0);
    expect(p.asked).toEqual(["Proceed? [y/N] "]);
    expect(first.out).toBe(`Mapped linked folder ${ID.toLowerCase()} to ${shoot}.\n`);
    // The same folder again changes nothing (no row); a new one moves it.
    expect((await finisherd(["folder", "map", ID.toLowerCase(), shoot])).code).toBe(0);
    const second = await finisherd(["folder", "map", ID, moved]);
    expect(second.code, second.err).toBe(0);
    // A refusal is the server's, printed as an error; nothing audited for it.
    const missing = await finisherd(["folder", "map", ID, join(tmp, "missing")]);
    expect(missing.code).toBe(3);
    expect(missing.err).toContain("INVALID_REQUEST");
    // Newest first.
    const rows = await audited();
    expect(rows.map((r) => [r.principalKind, r.outcome, r.details])).toEqual([
      ["console", "ok", { folderId: ID.toLowerCase(), moved: true }],
      ["console", "ok", { folderId: ID.toLowerCase() }],
    ]);
    expect(JSON.stringify(rows)).not.toContain(tmp);
    await owner.close();
  });
});

// Review of batch 2, blocker 1: the chain checks the root's canonical folder; the handler must
// write that folder, never resolve the path it was sent again (a link retargeted in between
// would map the id to a folder no check saw, and every asset under it with it).
describe("media.folder.map writes the folder the chain checked", () => {
  const by = { kind: "local", id: "console" };

  function chained(folders: LinkedFolders, before: () => void) {
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(1)!.principal = CONSOLE;
    const handlers = { "media.folder.map": (req: MediaFolderMapRequest) => Effect.suspend(() => (before(), mediaFolderMap(folders, req, by))) };
    const audit = { append: () => undefined } as unknown as Audit;
    const projects = { isOpen: () => false, dirOf: () => undefined, resolveBranch: () => Effect.succeed("main"), branches: () => Effect.succeed([]) };
    const chain = withChain(handlers, { connections, projects, audit } as never) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    return (root: string) => chain["media.folder.map"]!({ id: ID, root, challenge: issueChallenge(connections.get(1)!).code }, { client: { id: 1 }, headers: {} });
  }

  test.skipIf(WIN)("a_link_retargeted_after_the_check_does_not_move_the_write", async () => {
    const store = openControlStore(serverData, { serverId: "sid", checkpoint: false });
    try {
      const folders = new LinkedFolders(store.db);
      const inside = join(tmp, "inside");
      const outside = join(tmp, "outside");
      mkdirSync(inside);
      mkdirSync(outside);
      const link = join(tmp, "link");
      symlinkSync(inside, link);
      // Between the chain's check and the handler, the link moves out.
      const call = chained(folders, () => {
        rmSync(link);
        symlinkSync(outside, link);
      });
      expect(await Effect.runPromise(call(link))).toEqual({ folder: { id: ID.toLowerCase(), root: inside } });
      expect(folders.get(ID.toLowerCase())?.root).toBe(inside);
    } finally {
      await store.close();
    }
  });

  test.skipIf(WIN)("the_handler_refuses_a_root_that_is_not_the_canonical_folder", async () => {
    const store = openControlStore(serverData, { serverId: "sid", checkpoint: false });
    try {
      const folders = new LinkedFolders(store.db);
      const real = join(tmp, "real");
      mkdirSync(real);
      const link = join(tmp, "via");
      symlinkSync(real, link);
      // What the chain hands on is canonical; anything else changed after the check.
      const e = await Effect.runPromise(Effect.flip(folders.map({ id: ID, root: link }, by)));
      expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field: "root", reason: "notCanonical" } });
      expect(folders.list()).toEqual([]);
    } finally {
      await store.close();
    }
  });

  // Second review of batch 2, blocker 1: Node's string `realpath` decodes a name's bytes as
  // UTF-8, so a raw byte becomes U+FFFD and the path it answers names a sibling (another inode).
  // Such a root is refused before it is checked or written: `notUtf8`, as a location path's.
  test.skipIf(process.platform !== "linux")("a_root_whose_real_path_has_no_utf8_spelling_is_refused", async () => {
    const store = openControlStore(serverData, { serverId: "sid", checkpoint: false });
    try {
      const folders = new LinkedFolders(store.db);
      const raw = Buffer.concat([Buffer.from(join(tmp, "a")), Buffer.from([0xff])]);
      mkdirSync(raw);
      mkdirSync(join(tmp, "a\uFFFD"));
      const link = join(tmp, "link");
      symlinkSync(raw, link);
      const notUtf8 = { code: "INVALID_REQUEST", details: { field: "root", reason: "notUtf8" } };
      // Through the chain: refused there, before the handler runs.
      let ran = false;
      const call = chained(folders, () => void (ran = true));
      expect(await Effect.runPromise(Effect.flip(call(link)))).toMatchObject(notUtf8);
      expect(ran).toBe(false);
      // The handler's own check, for a root sent past the chain; an unpaired surrogate too.
      expect(await Effect.runPromise(Effect.flip(folders.map({ id: ID, root: link }, by)))).toMatchObject(notUtf8);
      expect(await Effect.runPromise(Effect.flip(folders.map({ id: ID, root: join(tmp, "b\ud800") }, by)))).toMatchObject(notUtf8);
      expect(await Effect.runPromise(Effect.flip(call(join(tmp, "b\ud800"))))).toMatchObject(notUtf8);
      expect(folders.list()).toEqual([]);
    } finally {
      await store.close();
    }
  });

  // The optional point: the re-check reads the folder's own real path, never one rebuilt from
  // its parent, so a folder gone after its `stat` is not mapped (an offline mapping).
  test("a_folder_gone_after_its_stat_is_not_mapped", async () => {
    const store = openControlStore(serverData, { serverId: "sid", checkpoint: false });
    try {
      const folders = new LinkedFolders(store.db);
      const gone = join(tmp, "gone");
      mkdirSync(gone);
      afterStat.hook = (p) => p === gone && rmSync(gone, { recursive: true });
      const e = await Effect.runPromise(Effect.flip(folders.map({ id: ID, root: gone }, by)));
      expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field: "root", reason: "notFound" } });
      expect(folders.list()).toEqual([]);
    } finally {
      await store.close();
    }
  });
});
