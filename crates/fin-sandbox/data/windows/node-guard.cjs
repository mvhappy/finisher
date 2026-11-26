// Finisher's Node guard for the Windows sandbox (plan 7C Decision 25). Loaded with `--require`
// by Node processes `fin-sandbox-exec` starts in an AppContainer (and, through NODE_OPTIONS,
// by Node processes they start). Inside a container libuv cannot create the named pipes it
// uses for piped stdio (`\\?\pipe\uv\...`), and a `child_process` call with piped stdio hangs
// forever. On the first such call this guard probes, off the main thread, whether a pipe of
// that kind can be made; if it cannot (or the probe takes longer than PROBE_MS), the call
// throws WINDOWS_NODE_PIPES instead of hanging. A probe that passes is cached and the guard
// changes nothing, so it goes inert once Node ships the fix. A call with `ignore` stdio makes
// libuv open the NUL device, which some Windows builds' DACL denies to every AppContainer (no
// `ALL APPLICATION PACKAGES` write ACE; Windows Server 2025): the guard opens NUL once itself
// and, if access is denied, throws WINDOWS_NODE_NUL naming that cause instead of the bare
// access error. Without the marker variable (a process outside a container) it does nothing
// at all. No dependencies.
"use strict";

if (process.platform === "win32" && process.env.FIN_SANDBOX_NODE_GUARD === "1") {
  const cp = require("node:child_process");
  const { Worker } = require("node:worker_threads");
  const { syncBuiltinESMExports } = require("node:module");

  const PROBE_MS = 2000;
  const MESSAGE =
    "Node child processes with piped stdio are not supported inside the Windows sandbox " +
    "until Node ships the AppContainer pipe fix; see the Finisher README";
  let verdict; // undefined: not probed; true: pipes work; false: they do not

  const PROBE = `
    const { workerData } = require("node:worker_threads");
    const net = require("node:net");
    const flag = new Int32Array(workerData.sab);
    const done = (v) => { Atomics.store(flag, 0, v); Atomics.notify(flag, 0); };
    const name = "\\\\\\\\?\\\\pipe\\\\uv\\\\finisher-guard-" + process.pid + "-" + Date.now();
    const server = net.createServer();
    server.on("error", () => done(2));
    server.listen(name, () => { server.close(); done(1); });
  `;

  const pipesWork = () => {
    if (verdict !== undefined) return verdict;
    const sab = new SharedArrayBuffer(4);
    const flag = new Int32Array(sab);
    let worker;
    try {
      worker = new Worker(PROBE, { eval: true, workerData: { sab } });
      worker.unref();
      Atomics.wait(flag, 0, 0, PROBE_MS);
    } catch {
      // A probe that cannot run says nothing: treat the pipes as broken.
    }
    const answer = Atomics.load(flag, 0);
    if (worker) worker.terminate().catch(() => {});
    // Only a definite answer is kept: a probe that timed out (a loaded host) refuses this call
    // and is asked again next time.
    if (answer !== 0) verdict = answer === 1;
    return answer === 1;
  };

  const NUL_MESSAGE =
    "stdio \"ignore\" is not supported inside the Windows sandbox on this machine: Windows' " +
    "NUL device denies AppContainers access (its DACL has no ALL APPLICATION PACKAGES write " +
    "entry); use \"inherit\" or a file instead";
  // Per mode, whether NUL opens: undefined until probed; true: it opens; false: access denied.
  const nulVerdict = { r: undefined, w: undefined };

  // Whether this container can open NUL as libuv does for an `ignore` slot: read-only for
  // stdin, write-only for stdout and stderr, so each is probed (once) on its own. Only a
  // denial counts: any other error is left for the spawn itself to report.
  const nulWorks = (mode) => {
    if (nulVerdict[mode] !== undefined) return nulVerdict[mode];
    const fs = require("node:fs");
    try {
      fs.closeSync(fs.openSync("\\\\.\\NUL", mode));
      nulVerdict[mode] = true;
    } catch (e) {
      nulVerdict[mode] = !(e && (e.code === "EACCES" || e.code === "EPERM"));
    }
    return nulVerdict[mode];
  };

  // The NUL modes a `stdio` option needs: libuv opens NUL only for an `ignore` in the first
  // three slots (an `ignore` past them is just not passed), read for slot 0, write for 1 and 2.
  const nulModes = (stdio) => {
    if (stdio === "ignore") return ["r", "w"];
    if (!Array.isArray(stdio)) return [];
    const modes = [];
    if (stdio[0] === "ignore") modes.push("r");
    if (stdio[1] === "ignore" || stdio[2] === "ignore") modes.push("w");
    return modes;
  };

  const PIPES = new Set(["pipe", "overlapped", "ipc"]);
  // Whether a `stdio` option asks for a pipe (Node's defaults: three pipes; `fork` always has
  // its IPC channel, a pipe too).
  const piped = (stdio, fork) => {
    if (fork) return true;
    if (stdio === undefined || stdio === null) return true;
    if (typeof stdio === "string") return PIPES.has(stdio);
    if (!Array.isArray(stdio)) return false;
    for (let i = 0; i < Math.max(3, stdio.length); i++) {
      const s = stdio[i];
      if ((s === undefined || s === null) && i < 3) return true;
      if (typeof s === "string" && PIPES.has(s)) return true;
    }
    return false;
  };

  const optionsOf = (args) => {
    for (const a of args) if (a && typeof a === "object" && !Array.isArray(a)) return a;
    return undefined;
  };

  const refuse = (code = "WINDOWS_NODE_PIPES", message = MESSAGE) => {
    const e = new Error(message);
    e.code = code;
    return e;
  };

  // `exec` and `execFile` collect the output through pipes whatever `stdio` says, so they
  // always count as piped.
  const wrap = (name, fork) => {
    const real = cp[name];
    if (typeof real !== "function") return;
    cp[name] = function guarded(...args) {
      const opts = optionsOf(args.slice(1));
      const always = name === "exec" || name === "execFile";
      if ((always || piped(opts && opts.stdio, fork)) && !pipesWork()) {
        throw refuse();
      }
      if (nulModes(opts && opts.stdio).some((m) => !nulWorks(m))) {
        throw refuse("WINDOWS_NODE_NUL", NUL_MESSAGE);
      }
      return real.apply(this, args);
    };
  };

  for (const name of ["spawn", "spawnSync", "exec", "execSync", "execFile", "execFileSync"]) {
    wrap(name, false);
  }
  wrap("fork", true);
  syncBuiltinESMExports();
}
