import { mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join, relative, resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { finBinary, finEnv, failAfterRemoving, gpuArgs, makeRunRoot, removeRunDirs, serverEnv, serverLaunch } from "../harness/run-env.ts";

const made: string[] = [];
afterEach(() => {
  for (const d of made.splice(0)) rmSync(d, { recursive: true, force: true });
});

describe("the client-path run's folders (#317)", () => {
  it("run_root_behind_a_link_is_canonical", () => {
    // A temp dir reached through a link (macOS `/var` → `/private/var`, a Windows 8.3 TEMP).
    const real = mkdtempSync(join(tmpdir(), "fin-run-env-"));
    made.push(real);
    mkdirSync(join(real, "target"));
    const link = join(real, "link");
    symlinkSync(join(real, "target"), link, process.platform === "win32" ? "junction" : "dir");
    const { root, serverData, projectRoot } = makeRunRoot(link);
    made.push(serverData);
    expect(root.startsWith(realpathSync(join(real, "target")))).toBe(true);
    // What the server reports for a project it places in its root: the canonical folder.
    const placed = join(projectRoot, "Client path");
    mkdirSync(placed);
    const rel = relative(projectRoot, realpathSync(placed));
    expect(rel !== "" && !rel.startsWith("..") && !isAbsolute(rel)).toBe(true);
    expect(realpathSync.native(serverData)).toBe(serverData);
  });

  it("server_data_socket_fits_under_a_long_base", () => {
    // A deep FIN_PREVIEW_TARGET (#593): the server's socket must still fit `sun_path` (macOS: 103 bytes).
    const deep = join(mkdtempSync(join(tmpdir(), "fin-run-env-")), "a".repeat(60), "b".repeat(40));
    made.push(resolve(deep, "../.."));
    mkdirSync(deep, { recursive: true });
    const { root, serverData, projectRoot } = makeRunRoot(deep);
    made.push(serverData);
    expect(root.startsWith(realpathSync(deep))).toBe(true);
    expect(projectRoot.startsWith(root)).toBe(true);
    expect(realpathSync.native(serverData)).toBe(serverData);
    expect(Buffer.byteLength(join(serverData, "run", "fin.sock"))).toBeLessThanOrEqual(103);
  });

  it("server_data_socket_too_long_even_in_tmp_fails_with_a_hint", () => {
    const deep = mkdtempSync(join(tmpdir(), "fin-run-env-"));
    made.push(deep);
    const long = join(deep, "c".repeat(100));
    mkdirSync(long);
    expect(() => makeRunRoot(deep, long, "darwin")).toThrow(/TMPDIR/);
    // Neither folder is left behind.
    expect(readdirSync(long)).toEqual([]);
    expect(readdirSync(deep)).toEqual(["c".repeat(100)]);
  });

  it("missing_base_leaves_no_server_data", () => {
    const short = mkdtempSync(join(tmpdir(), "fin-run-env-"));
    made.push(short);
    expect(() => makeRunRoot(join(short, "missing", "base"), short)).toThrow();
    expect(readdirSync(short)).toEqual([]);
  });
});

describe("the client-path run's fin", () => {
  it("fin_env_scrubs_what_the_cli_tests_scrub", () => {
    const env = finEnv("/sd", { PATH: "/bin", FIN_SERVER: "x", FIN_CREDENTIAL: "c", FIN_PROJECT_DIR: "p", FIN_SESSION: "s", FIN_CALL: "1", FIN_DEADLINE_S: "3", FIN_DIAGNOSTICS: "1", DO_NOT_TRACK: "1" });
    expect(env).toEqual({ PATH: "/bin", FIN_SERVER_DATA: "/sd", FIN_SECRETS: "file", FIN_TEST_CHECK_OUTPUT: "1" });
  });

  it("server_env_keeps_secrets_in_files", () => {
    // 6F Task 25: a harness server in `auto` stored its data key in the OS keychain (Windows'
    // Credential Manager, the macOS Keychain) and nothing removed it; hundreds of runs filled the
    // Windows store until no entry could be added. Every harness server keeps its secrets in its
    // own server data, which the run removes.
    expect(serverEnv({ PATH: "/bin", FIN_SECRETS: "keychain" }, { FIN_X: "1" }, "/bins")).toEqual({ PATH: "/bin", FIN_X: "1", FIN_NODE_BINARY_DIR: "/bins", FIN_SECRETS: "file" });
    expect(serverEnv({ PATH: "/bin" }, {}, undefined)).toEqual({ PATH: "/bin", FIN_SECRETS: "file" });
  });

  it("server_launch_runs_finisherd_with_the_server_env", () => {
    // What `fixtures.ts` `launchServer` spawns: finisherd from the checkout, on the run's server
    // data, serving the harness folder, with `serverEnv`'s environment (secrets in files).
    const l = serverLaunch("/repo", { serverData: "/sd", dist: "/dist", binaryDir: "/bins", extra: { FIN_X: "1" } }, { PATH: "/bin", FIN_SECRETS: "auto" }, "/node");
    expect(l.command).toBe("/node");
    expect(l.args).toEqual([join("/repo", "apps/finisherd/src/main.ts"), "--server-data", "/sd", "--preview-harness", "/dist"]);
    expect(l.env).toEqual(serverEnv({ PATH: "/bin", FIN_SECRETS: "auto" }, { FIN_X: "1" }, "/bins"));
    expect(l.env.FIN_SECRETS).toBe("file");
  });

  it("gpu_args_per_platform", () => {
    const base = ["--enable-unsafe-webgpu", "--autoplay-policy=no-user-gesture-required"];
    const swiftshader = ["--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-angle=swiftshader", "--use-vulkan=swiftshader"];
    expect(gpuArgs("linux", {})).toEqual([...base, ...swiftshader]);
    expect(gpuArgs("darwin", {})).toEqual([...base, "--enable-gpu"]);
    // Windows: the GPU on, and Dawn's DXC off (the headless shell ships no dxcompiler.dll; 6F Task 25).
    expect(gpuArgs("win32", {})).toEqual([...base, "--enable-gpu", "--disable-dawn-features=use_dxc"]);
    expect(gpuArgs("win32", { FIN_HARNESS_SWIFTSHADER: "1" })).toEqual([...base, ...swiftshader]);
  });

  it("fin_binary_is_the_release_build_of_the_target_dir", () => {
    expect(finBinary("/repo", {}, "linux")).toBe(join(resolve("/repo", "target"), "release", "fin"));
    expect(finBinary("/repo", { CARGO_TARGET_DIR: "/t" }, "win32")).toBe(join(resolve("/t"), "release", "fin.exe"));
  });

  it("run_dirs_are_removed_with_retries", () => {
    // #593: on Windows a just-stopped server's workers still hold files for a moment (EPERM);
    // Node's rm retries EBUSY/EPERM only when asked. Every folder is tried even if one fails.
    const calls: Array<{ path: string; opts: { maxRetries?: number; retryDelay?: number } }> = [];
    const rm = (path: string, opts: { maxRetries?: number; retryDelay?: number }) => {
      calls.push({ path, opts });
      if (path === "a") throw Object.assign(new Error("EPERM"), { code: "EPERM" });
    };
    expect(() => removeRunDirs(["a", undefined, "b"], rm)).toThrow("EPERM");
    expect(calls.map((c) => c.path)).toEqual(["a", "b"]);
    for (const { opts } of calls) {
      expect(opts).toMatchObject({ recursive: true, force: true });
      expect(opts.maxRetries).toBeGreaterThanOrEqual(10);
      expect(opts.retryDelay).toBeGreaterThan(0);
    }
  });

  it("a_failed_cleanup_keeps_the_original_error", () => {
    // Review of #593: on an error path the reason the run failed must survive a failed cleanup.
    const cause = new Error("finisherd exited 1: SERVER_DATA_UNSAFE");
    const ok = () => undefined;
    expect(() => failAfterRemoving(cause, ["a"], ok)).toThrow(cause);
    const locked = () => {
      throw Object.assign(new Error("EPERM"), { code: "EPERM" });
    };
    let thrown: unknown;
    try {
      failAfterRemoving(cause, ["a"], locked);
    } catch (e) {
      thrown = e;
    }
    expect(thrown).toBeInstanceOf(AggregateError);
    expect((thrown as AggregateError).message).toContain("SERVER_DATA_UNSAFE");
    expect((thrown as AggregateError).errors[0]).toBe(cause);
  });
});
