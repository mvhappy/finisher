// The cold plugin kind (8C Task 15, Decision 13; pl §3.5): `coldPluginKind` runs one process per
// job under 5C's job directory, with `in/` (read-only) and `out/` (its only write root) named to
// the plugin as the handles `in` and `out` (their roots fixed at spawn, `FIN_PLUGIN_ROOT_IN|OUT`),
// never `--warm`. The 8B probe serves the cold `test.echo` op here; `analysis-kind.test.ts` covers
// `plugin.analyze` on the same machinery.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { rootEnvName } from "../src/plugins/host/cold.ts";
import { closeColdRigs, coldEcho, coldRig, gone } from "./support/plugin-cold-rig.ts";
import { pluginConfined } from "./support/plugin-tmp.ts";

afterEach(closeColdRigs);

describe("coldPluginKind", () => {
  test("rootEnvName matches the shared handle vectors", () => {
    const vectors = JSON.parse(readFileSync(join(import.meta.dirname, "..", "..", "..", "crates", "fin-plugin-api", "tests", "fixtures", "handle-vectors.json"), "utf8")) as { handles: { valid: Array<{ handle: string; env: string }> } };
    for (const v of vectors.handles.valid) expect(rootEnvName(v.handle)).toBe(v.env);
  });

  test("cold_job_gets_in_and_out_dirs", async () => {
    const rig = await coldRig({ register: coldEcho });
    const op = { op: "cold", observe: true, write: [{ handle: "out", path: "o.txt" }, { handle: "in", path: "i.txt" }] };
    const job = await rig.wait((await rig.submit("test.echo", { value: op })).id);
    expect(job.state, JSON.stringify(job.error)).toBe("succeeded");
    const seen = rig.observed(job);
    const jobDir = join(rig.serverData, "jobs", job.id);
    expect(seen.handles).toMatchObject({ in: { kind: "dir", access: "read" }, out: { kind: "dir", access: "readWrite" }, pkg: { kind: "dir", access: "read" }, tmp: { kind: "dir", access: "readWrite" } });
    const roots = seen.roots as Record<string, string>;
    expect(roots.FIN_PLUGIN_ROOT_IN).toBe(join(jobDir, "in"));
    expect(roots.FIN_PLUGIN_ROOT_OUT).toBe(join(jobDir, "out"));
    // `out/` is the job's write root; `in/` is read-only to it under the plugin profile.
    expect((seen.writes as Record<string, string>)["out/o.txt"]).toBe("ok");
    if (pluginConfined()) expect((seen.writes as Record<string, string>)["in/i.txt"]).not.toBe("ok");
    // No host path and no host-only key reaches the plugin's `start`.
    expect(seen.startLine).not.toContain(rig.serverData);
    expect(seen.startLine).not.toContain("$coldRoots");
  });

  test("cold_job_never_warm", async () => {
    const rig = await coldRig({ register: coldEcho });
    const one = await rig.wait((await rig.submit("test.echo", { value: { op: "cold", observe: true } })).id);
    const two = await rig.wait((await rig.submit("test.echo", { value: { op: "cold", observe: true } })).id);
    for (const j of [one, two]) expect(j.state, JSON.stringify(j.error)).toBe("succeeded");
    const [a, b] = [rig.observed(one), rig.observed(two)];
    // One process per job, never `--warm`, and each gone once its job ended (it exits on its own).
    expect(a.pid).not.toBe(b.pid);
    for (const s of [a, b]) {
      expect(s.argv).not.toContain("--warm");
      expect(gone(s.pid as number)).toBe(true);
    }
    expect(rig.engine.workers().warm.filter((w) => w.family === "plugin")).toEqual([]);
  });
});

