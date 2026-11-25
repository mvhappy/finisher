// Who is at the other end of a local connection (plan 7D/7E auto modes, Task AM-Q6): a Unix
// socket's peer pid, a process's parent and start time (`crates/fin-node/src/peer.rs`); and the
// marked sweep's macOS reads (issue #527): a process's environment, every pid (`src/proc_env.rs`).
import { native } from "./native.js";

export function unixPeerPid(fd) {
  return native.unixPeerPid(fd);
}

export function processInfo(pid) {
  return native.processInfo(pid) ?? null;
}

export function processStartTime(pid) {
  return native.processStartTime(pid) ?? null;
}

export function processEnvironment(pid) {
  return native.processEnvironment(pid) ?? null;
}

export function processIds() {
  return native.processIds();
}
