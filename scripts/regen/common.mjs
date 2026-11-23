// Shared helpers of `scripts/regen.mjs` (#230): the failure type, git and generator spawning, and
// the interrupt state the signal handler sets.
import { spawn as spawnChild, spawnSync } from "node:child_process";

export class Fail extends Error {
  constructor(message, code = 1) {
    super(message);
    this.code = code;
  }
}

export function git(root, ...args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "buffer", maxBuffer: 256 * 1024 * 1024 });
  return { ok: r.status === 0, out: r.stdout, err: r.stderr?.toString() ?? "" };
}

export const has = (root, rev) => git(root, "cat-file", "-e", rev).ok;

/** A short command run at the root ("node" is this Node), its output captured. */
export function spawnCapture(root, argv) {
  const [cmd, ...args] = argv;
  return spawnSync(cmd === "node" ? process.execPath : cmd, args, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
}

const SIGNALS = { SIGHUP: 1, SIGINT: 2, SIGTERM: 15 };
const state = { child: null, signal: null };

/** On SIGHUP/SIGINT/SIGTERM: remember it and stop the generator that runs (our own child, by its PID);
 * the run then fails with REGEN_INTERRUPTED and its failure path restores what it changed. */
export function trapSignals() {
  const on = (signal) => {
    state.signal ??= signal;
    state.child?.kill(signal);
  };
  for (const s of Object.keys(SIGNALS)) process.on(s, on);
  return () => {
    for (const s of Object.keys(SIGNALS)) process.off(s, on);
  };
}

export function checkInterrupted() {
  if (state.signal) throw new Fail(`REGEN_INTERRUPTED ${state.signal}: the run is undone`, 128 + SIGNALS[state.signal]);
}

/** A generator run at the root with its output passed through; resolves to its exit. The event
 * loop keeps running meanwhile, so a signal reaches the handler while the generator runs. */
export async function runCommand(root, argv) {
  checkInterrupted();
  const [cmd, ...args] = argv;
  const r = await new Promise((done) => {
    const child = spawnChild(cmd === "node" ? process.execPath : cmd, args, { cwd: root, stdio: ["ignore", "inherit", "inherit"] });
    state.child = child;
    child.on("error", (error) => done({ status: null, signal: null, error }));
    child.on("exit", (status, signal) => done({ status, signal }));
  });
  state.child = null;
  checkInterrupted();
  return r;
}
