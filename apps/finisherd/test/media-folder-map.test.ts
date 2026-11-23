// `media.folder.map {id, root}` on the wire (arch D40, plan arch-schema9 Task 7.3): the owner
// maps a linked folder, by the id the records name it with, to a folder on this server. Gated as
// `library.add` is: `library.admin` (human-only, with the console's challenge code) and the root
// checked against a device's roots (`libraryRoot`; the device side is `device-roots.test.ts`).
// The row logic itself is `media-roots.test.ts`'.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { FinRpcs, HUMAN_ONLY, RPC_SCOPES } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { RPC_ONLY } from "../src/agent/command-of.ts";
import { confirmed, connectProved, type Exit, ok, type RunningServer, startServer } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let server: RunningServer | undefined;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-folder-map-")));
  serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const ID = "01JF0000000000000000000007";
const failed = (e: Exit) => (e.ok ? undefined : e.error);

describe("media.folder.map's rule", () => {
  test("library_admin_human_only_root_checked_as_library_adds", () => {
    expect(FinRpcs.requests.has("media.folder.map")).toBe(true);
    expect(RPC_SCOPES["media.folder.map"]).toEqual(RPC_SCOPES["library.add"]);
    expect(RPC_SCOPES["media.folder.map"]).toMatchObject({ scopes: ["library.admin"], resolve: ["libraryRoot"] });
    expect(HUMAN_ONLY.has("library.admin")).toBe(true);
    // No `fin` command names it (a person's call, as `library.add`).
    expect(RPC_ONLY.has("media.folder.map")).toBe(true);
  });
});

describe("media.folder.map on a running server", () => {
  test("the console maps and remaps; a bad id or a missing folder is refused; fin is refused", { timeout: 120_000 }, async () => {
    server = await startServer(serverData);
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
    // Accepted: the id kept lower-case, the root canonical; mapping it again moves it.
    expect(ok(await confirmed(owner, "media.folder.map", { id: ID, root: shoot }))).toEqual({ folder: { id: ID.toLowerCase(), root: shoot } });
    expect(ok(await confirmed(owner, "media.folder.map", { id: ID.toLowerCase(), root: join(moved, ".") }))).toEqual({ folder: { id: ID.toLowerCase(), root: moved } });
    for (const [payload, field, reason] of [
      [{ id: "not-a-ulid", root: shoot }, "id", "notUlid"],
      [{ id: ID, root: join(tmp, "missing") }, "root", "notFound"],
      [{ id: ID, root: join(tmp, "file.mov") }, "root", "notDirectory"],
      [{ id: ID, root: "relative/dir" }, "root", "relative"],
    ] as const) {
      expect(failed(await confirmed(owner, "media.folder.map", payload)), `${field} ${reason}`).toMatchObject({ code: "INVALID_REQUEST", details: { field, reason } });
    }
    await owner.close();
  });
});
