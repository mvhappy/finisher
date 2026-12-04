// One reading of the install, one opening per manifest (#831, Codex review of 885798e61; spec 7
// §4.6, `codex/host.ts` `launchEvidence`): within a reading the WinGet verdict, the manifest's
// identity and its release all come from one descriptor and its bytes, and a file whose identity
// moved before the reading ended is a change. The Windows install is a fake file system whose
// names map to real files here, so the identities are real ones: `statSync` is mapped the same
// way for the code that takes an identity by path.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

const names = vi.hoisted(() => new Map<string, string>());
vi.mock("node:fs", async (orig) => {
  const m = await orig<typeof import("node:fs")>();
  const statSync = ((p: string, o?: object) => m.statSync(names.get(p) ?? p, o)) as typeof m.statSync;
  return { ...m, statSync, default: { ...m, statSync } };
});

const { checkCodeModeHost, checkCodeModeHostVersion, recheckCodeModeHost } = await import("../src/agent/codex/host.ts");
const { NODE_HOST_FS, resolveCodeModeHost, wingetManifestVerdict } = await import("../src/agent/codex/host-resolve.ts");
type HostFs = import("../src/agent/codex/host-resolve.ts").HostFs;

let tmp: string;
beforeEach(() => {
  tmp = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-codex-reading-")));
});
afterEach(() => {
  names.clear();
  rmSync(tmp, { recursive: true, force: true });
});

function thrown(f: () => unknown): FinError | undefined {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  return undefined;
}

const manifest = (entrypoint: string) => JSON.stringify({ layoutVersion: 1, entrypoint, version: "1.0.0" });

/** WinGet's flat folder `C:\w` (a host in `codex-resources` and one beside `codex.exe`), each file a real one here. */
function flatInstall() {
  const dir = "C:\\w";
  const t = { codex: `${dir}\\codex.exe`, resources: `${dir}\\codex-resources\\codex-code-mode-host.exe`, sibling: `${dir}\\codex-code-mode-host.exe`, manifest: `${dir}\\codex-package.json` };
  for (const [i, p] of [t.codex, t.resources, t.sibling, t.manifest].entries()) {
    const real = join(tmp, `f${i}`);
    writeFileSync(real, p === t.manifest ? manifest("codex.exe") : "");
    names.set(p, real);
  }
  const home = "C:\\home";
  mkdirSync(join(tmp, "home"));
  names.set(home, join(tmp, "home"));
  const dirs = [dir, `${dir}\\codex-resources`, home];
  const real = (p: string) => names.get(p) ?? join(tmp, "absent");
  /** Called on each `realpath`; a test's hook. */
  let onRealpath = (_p: string) => {};
  const fs: HostFs = {
    isFile: (p) => !dirs.includes(p) && NODE_HOST_FS.isFile(real(p)),
    isDir: (p) => dirs.includes(p),
    read: (p) => NODE_HOST_FS.read(real(p)),
    realpath: (p) => {
      onRealpath(p);
      return names.has(p) ? p : undefined;
    },
    exists: (p) => names.has(p) && NODE_HOST_FS.exists(real(p)),
    // The real descriptor's record (the identity `fstat`'s), at the fake name.
    open: (p) => NODE_HOST_FS.open!(real(p)),
  };
  return { ...t, fs, home, rewrite: (text: string) => writeFileSync(real(t.manifest), text), hook: (f: (p: string) => void) => (onRealpath = f) };
}

describe("one reading, one opening per manifest (Codex review of 885798e61)", () => {
  test("a_manifest_rewritten_during_the_child_homes_reading_is_a_change", () => {
    // The review's case: during the child-home reading, after the resolver judged WinGet's manifest
    // (`codex.exe`: the flat layout, so the resource host) and its identity was taken, the manifest
    // is rewritten to name `other.exe` with the same version. Codex then rejects the flat layout and
    // starts the sibling host, so the guard must not pass with the resource host.
    const t = flatInstall();
    const host = checkCodeModeHost(t.codex, { platform: "win32", fs: t.fs, isFile: t.fs.isFile });
    expect(host).toMatchObject({ path: t.resources, manifest: t.manifest, manifestVersion: "1.0.0" });
    const child = { CODEX_HOME: t.home };
    // Unchanged, the launch passes, at the exec as before it.
    expect(recheckCodeModeHost(host, "win32", t.fs)).toBe(t.resources);
    expect(recheckCodeModeHost(host, "win32", t.fs, child)).toBe(t.resources);
    // The rewrite lands once the child-home reading has read the manifest: at its next look at the
    // manifest's or the host's path (the second resolution of the child's home starts that reading;
    // the guard's own `childCodexHome` is the first).
    let homes = 0;
    let done = false;
    t.hook((p) => {
      if (p === t.home) homes++;
      else if (homes >= 2 && !done && (p === t.manifest || p === t.resources)) {
        t.rewrite(manifest("other.exe"));
        done = true;
      }
    });
    const e = thrown(() => recheckCodeModeHost(host, "win32", t.fs, child));
    expect(done).toBe(true);
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "binaryChanged", at: t.resources } });
    expect(e?.message).toContain(`${t.manifest} changed while Finisher read it`);
    // What Codex makes of it now: no flat layout, the sibling host.
    expect(wingetManifestVerdict(t.fs.read(t.manifest), "codex.exe")).toBe("rejected");
    expect(resolveCodeModeHost(t.codex, "win32", t.home, t.fs)).toMatchObject({ path: t.sibling });
    // A later launch sees another manifest from the start.
    t.hook(() => {});
    expect(thrown(() => recheckCodeModeHost(host, "win32", t.fs, child))).toMatchObject({ details: { reason: "binaryChanged" } });
  });

  test("the_manifest_is_opened_once_per_reading", () => {
    const t = flatInstall();
    const opened: string[] = [];
    const fs: HostFs = { ...t.fs, read: () => ({ uncertain: "read by path" }), open: (p) => (opened.push(p), t.fs.open!(p)) };
    const host = checkCodeModeHost(t.codex, { platform: "win32", fs, isFile: fs.isFile });
    expect(host).toMatchObject({ path: t.resources, manifestVersion: "1.0.0" });
    expect(opened.filter((p) => p === t.manifest)).toHaveLength(1);
    opened.length = 0;
    expect(recheckCodeModeHost(host, "win32", fs, { CODEX_HOME: t.home })).toBe(t.resources);
    // One opening for each of the two readings, none by path.
    expect(opened.filter((p) => p === t.manifest)).toHaveLength(2);
  });

  test("a_root_manifest_beside_no_bin_folder_is_untested_and_still_refused", () => {
    // Codex never tests the package root's manifest of a `codex-resources` binary when the package
    // has no `bin` folder; one there is reported untested, and a package-less codex beside it is
    // still refused.
    const files = new Set(["/p/codex-resources/codex", "/p/codex-resources/codex-code-mode-host", "/p/codex-package.json"]);
    const dirs = ["/p", "/p/codex-resources"];
    const fs: HostFs = { isFile: (p) => files.has(p), isDir: (p) => dirs.includes(p), read: () => manifest("codex"), realpath: (p) => (files.has(p) || dirs.includes(p) ? p : undefined), exists: (p) => files.has(p) || dirs.includes(p) };
    expect(resolveCodeModeHost("/p/codex-resources/codex", "linux", undefined, fs).manifests).toEqual([{ at: "/p/codex-package.json", verdict: "untested" }]);
    const host = checkCodeModeHost("/p/codex-resources/codex", { platform: "linux", fs, isFile: fs.isFile });
    expect(host.manifestRejected).toBe("/p/codex-package.json");
    expect(thrown(() => checkCodeModeHostVersion(host, "1.0.0"))).toMatchObject({ details: { reason: "codeModeHostMismatch" } });
  });
});
