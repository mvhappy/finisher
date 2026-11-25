// 6F Task 5 review: `fonts.url {projectId, sha256}` through the server's chain and its production
// wiring (`media/wiring.ts` hands `fontUrls` to `MediaProxyTag`, `handlers.ts` serves it). A
// principal without `project.read` is refused by the chain; a project out of the caller's reach is
// the chain's `PROJECT_NOT_FOUND`, as one that does not exist. Within reach, a face pinned from the
// font cache and one pinned from a font asset are both served over the loopback listener.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Scope } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { CONSOLE } from "../src/principal.ts";
import { AgentServer, code } from "./support/agent-server.ts";
import { fastFingerprint } from "./support/media.ts";
import { commit, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let server: AgentServer;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-font-url-chain-")));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

const sha = (b: Buffer) => createHash("sha256").update(b).digest("hex");
const bytes = (n: number, seed: number): Buffer => {
  const b = Buffer.alloc(n);
  for (let i = 0; i < n; i++) b[i] = (i * 7 + seed) % 251;
  return b;
};
const CACHED = bytes(5000, 1);
const FROM_ASSET = bytes(6000, 2);
const face = (family: string, file: Buffer, source: Record<string, unknown>) => ({ family, weight: 400, italic: false, face: 0, sha256: sha(file), size: file.length, format: "ttf", scripts: ["Latn"], source });

describe("fonts.url through the chain", () => {
  test("font_url_chain_and_wiring: scope, reach, and both sources served by the production wiring", { timeout: 60_000 }, async () => {
    await server.start();
    const local = await server.local();
    const dir = join(tmp, "P");
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
    const other = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "Q"), name: "Q", rate: "30" })).projectId;
    mkdirSync(join(dir, "fonts"), { recursive: true });
    const assetFile = join(dir, "fonts", "imported.ttf");
    writeFileSync(assetFile, FROM_ASSET);
    ok(
      await commit(
        local,
        projectId,
        tx("01T00000000000000000000001", 0, [
          { op: "font.pin", key: "Face|400|normal", pin: face("Face", CACHED, { type: "catalog", entry: "face", style: "regular", catalog: "2026.11.1" }) },
          { op: "asset.add", id: "$f", location: { root: { kind: "project" }, path: "fonts/imported.ttf" }, fingerprint: fastFingerprint(assetFile), kind: "font", font: { sha256: sha(FROM_ASSET), size: FROM_ASSET.length, format: "ttf", faces: [{ family: "Imported", index: 0, italic: false, scripts: ["Latn"], weight: 400 }] } },
          { op: "font.pin", key: "Imported|400|normal", pin: face("Imported", FROM_ASSET, { type: "asset", asset: "$f" }) },
        ]),
      ),
    );
    mkdirSync(join(serverData, "fonts"), { recursive: true });
    writeFileSync(join(serverData, "fonts", sha(CACHED)), CACHED);

    // The production wiring: both faces' URLs serve their bytes over the loopback listener.
    const base = `http://127.0.0.1:${server.info.wsPort}`;
    for (const file of [CACHED, FROM_ASSET]) {
      const got = ok<{ url: string; expiresAt: number }>(await local.call("fonts.url", { projectId, sha256: sha(file) }));
      expect(got.url).toMatch(new RegExp(`^/media/cap/[A-Za-z0-9_-]{43}/${sha(file)}$`));
      const res = await fetch(base + got.url);
      expect(res.status).toBe(200);
      expect(Buffer.from(await res.arrayBuffer()).equals(file)).toBe(true);
    }

    // A principal without `project.read` is refused by the chain, before the handler.
    const mint = (label: string, scopes: Scope[], projects: string[]) => server.core.credentials.base.credentials.mint(CONSOLE, { kind: "agent", label, scopes, projects });
    const noRead = await server.proveAs(mint("no read", ["server.read"], [projectId]).file);
    ok(noRead.exit);
    expect(code(await noRead.client.call("fonts.url", { projectId, sha256: sha(CACHED) }))).toBe("SCOPE_DENIED");

    // Out of reach: the chain's PROJECT_NOT_FOUND, as for a project that does not exist.
    const inQ = await server.proveAs(mint("reads Q", ["project.read"], [other]).file);
    ok(inQ.exit);
    expect(code(await inQ.client.call("fonts.url", { projectId, sha256: sha(CACHED) }))).toBe("PROJECT_NOT_FOUND");
    expect(code(await inQ.client.call("fonts.url", { projectId: "01JP0000000000000000000000", sha256: sha(CACHED) }))).toBe("PROJECT_NOT_FOUND");
    // In its own project, a file Q does not pin is the handler's NOT_FOUND.
    expect(code(await inQ.client.call("fonts.url", { projectId: other, sha256: sha(CACHED) }))).toBe("NOT_FOUND");
  });
});
