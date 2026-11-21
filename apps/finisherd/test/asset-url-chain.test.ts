// 6F Task 12 review 4: `media.url {projectId, asset}` through the server's chain. The rule
// resolves `projectId` (`resolve: BRANCH`), so the chain answers a project out of the caller's
// reach before the handler runs: `PROJECT_NOT_FOUND`, the same code as for a project that does
// not exist. Within reach, an asset that is not there (or not a graphic) is the handler's one
// `NOT_FOUND`.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-asset-url-chain-")));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

describe("media.url through the chain", () => {
  test("asset_url_out_of_reach_is_project_not_found: another project, as an unknown one", async () => {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    const other = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "Q"), name: "Q", rate: "30" })).projectId;
    const added = ok<{ bindings: Record<string, string> }>(await commit(local, other, tx("01T00000000000000000000001", 0, [addAsset()])));
    const asset = added.bindings.$a!;
    const session = await open(server.core, local, projectId);
    const agent = await server.agent(session.credentialPath);
    // An agent with `project.read` on P only: Q, and a project that does not exist, are one code.
    const inQ = await agent.call("media.url", { projectId: other, asset });
    const unknown = await agent.call("media.url", { projectId: "01JP0000000000000000000000", asset });
    expect(code(inQ)).toBe("PROJECT_NOT_FOUND");
    expect(code(unknown)).toBe("PROJECT_NOT_FOUND");
    // In its own project an asset that is not there is the handler's NOT_FOUND (the chain let it through).
    expect(code(await agent.call("media.url", { projectId, asset: "as-not-there" }))).toBe("NOT_FOUND");
    // The owner reaches Q: the same asset (a video original) is that NOT_FOUND too, never a hint.
    expect(code(await local.call("media.url", { projectId: other, asset }))).toBe("NOT_FOUND");
  });
});
