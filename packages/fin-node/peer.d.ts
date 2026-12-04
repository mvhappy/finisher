// Types of `peer.js` (re-exported by `sandbox.d.ts`, and so by `index.d.ts`).

/**
 * The pid of the peer of the accepted Unix socket `fd`. Linux (`SO_PEERCRED`): the process that
 * connected, as recorded at `connect`. macOS (`LOCAL_PEERPID`): the last process to use (send,
 * receive, poll) the peer's end, which is the connector until it hands the socket to a process that
 * uses it. Throws elsewhere, and for an fd that is not a connected socket.
 */
export declare function unixPeerPid(fd: number): number;

/** A live process's parent and start time. */
export interface ProcessFacts {
  readonly ppid: number;
  /**
   * When it started, in decimal: clock ticks since boot (Linux), microseconds since the epoch
   * (macOS), 100 ns units since 1601 (Windows). Starts compare only within one OS.
   */
  readonly start: string;
}

/** The parent and start time of `pid` while it runs; `null` when it is gone, a zombie or unreadable. */
export declare function processInfo(pid: number): ProcessFacts | null;

/** `processInfo(pid).start` alone (on Windows without a snapshot of the processes); `null` as there. */
export declare function processStartTime(pid: number): string | null;

/**
 * The environment entries of `pid` (`sysctl(KERN_PROCARGS2)`, split: never its arguments, the
 * executable's path or the padding between them); `null` when it is not ours to read (another
 * user's, gone, a zombie). macOS only (issue #527, the marked sweep): throws elsewhere, and on any
 * other failure.
 */
export declare function processEnvironment(pid: number): string[] | null;

/** Every process's pid (`proc_listallpids`). macOS only: throws elsewhere, and when the table cannot be read. */
export declare function processIds(): number[];
