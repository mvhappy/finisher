// The plugin UI stream's subscribers (plan 8K Task 9; first-class spec §5.9, §5.15): one per
// connection and project, on the branch its client views. `plugin.ui.subscribe` adds one (a
// person's client, `project.read`), `plugin.ui.subscribe.update` moves it to another branch on
// the same stream, and the connection's close removes it. Who gets an item is decided here, from
// the subscriptions alone, never from the caller of what raised it:
// - a **toast** goes to every subscriber of its project;
// - a **reveal** to the subscribers of its project viewing its branch when it is sent (a client
//   that moved away meanwhile gets nothing), each viewer its own item (`notices.ts`: only the
//   person who raised it gets `open`), and the hub answers which connections it reached: only
//   they may open it;
// - a **state change** to the subscribers of its project and branch whose own authority for the
//   plugin is the one the state was set under (an agent's state never reaches a person).
// A subscriber whose connection now carries another principal, or one that no longer reaches the
// project, gets nothing. Each subscriber holds a bounded queue; the oldest items go first when a
// slow client falls behind. A connection holds at most `UI_STREAMS_PER_CONNECTION` streams.
import type { Principal } from "@finisher/contracts";
import type { PluginUiStreamItem } from "@finisher/core-types";

/** The most items a subscriber's queue holds before the oldest go. */
export const UI_STREAM_BUFFER = 256;
/** The most `plugin.ui.subscribe` streams one connection holds at once. */
export const UI_STREAMS_PER_CONNECTION = 8;

export interface UiSubscriber {
  /** `<transport>:<client id>`: the connection. */
  readonly conn: string;
  readonly projectId: string;
  /** The branch id the client views. */
  branch: string;
  /** Who subscribed (kind and id): the connection's principal must still be them. */
  readonly who: Pick<Principal, "kind" | "id">;
  /** The connection's principal now (`undefined`: closed). */
  readonly principal: () => Principal | undefined;
  readonly push: (item: PluginUiStreamItem) => void;
}

export interface UiHub {
  /** Adds `s`; the returned function removes it. `undefined`: its connection holds `UI_STREAMS_PER_CONNECTION` already, and nothing was added. */
  add(s: UiSubscriber): (() => void) | undefined;
  /** Moves `conn`'s subscriptions on `projectId` to `branch`; false when it has none. */
  move(conn: string, projectId: string, branch: string): boolean;
  /** The connection closed: its subscriptions go. */
  close(conn: string): void;
  toast(projectId: string, item: PluginUiStreamItem): void;
  /** Sends each viewer of `projectId`'s `branch` its own item (`itemFor` its principal now); the connections it reached. */
  reveal(projectId: string, branch: string, itemFor: (viewer: Principal) => PluginUiStreamItem): ReadonlySet<string>;
  /** Sends `item` to the viewers of `projectId`'s `branch` for whom `mine` holds (their authority is the state's). */
  state(projectId: string, branch: string, mine: (p: Principal) => boolean, item: PluginUiStreamItem): void;
  /** How many subscriptions there are (tests). */
  size(): number;
}

export function makeUiHub(): UiHub {
  const subs = new Set<UiSubscriber>();
  /** The live principal of `s`, while it is still who subscribed and reaches the project. */
  const live = (s: UiSubscriber): Principal | undefined => {
    const p = s.principal();
    const same = p !== undefined && p.kind === s.who.kind && p.id === s.who.id; // kind-check: the same principal as subscribed, not a class of kinds
    return same && (p.projects === "*" || p.projects.includes(s.projectId)) ? p : undefined;
  };
  const each = (projectId: string, branch: string | undefined, f: (s: UiSubscriber, p: Principal) => void): void => {
    for (const s of subs) {
      if (s.projectId !== projectId || (branch !== undefined && s.branch !== branch)) continue;
      const p = live(s);
      if (p !== undefined) f(s, p);
    }
  };
  return {
    add(s) {
      if ([...subs].filter((x) => x.conn === s.conn).length >= UI_STREAMS_PER_CONNECTION) return undefined;
      subs.add(s);
      return () => void subs.delete(s);
    },
    move(conn, projectId, branch) {
      let moved = false;
      for (const s of subs) {
        if (s.conn !== conn || s.projectId !== projectId) continue;
        s.branch = branch;
        moved = true;
      }
      return moved;
    },
    close(conn) {
      for (const s of subs) if (s.conn === conn) subs.delete(s);
    },
    toast: (projectId, item) => each(projectId, undefined, (s) => s.push(item)),
    reveal(projectId, branch, itemFor) {
      const to = new Set<string>();
      each(projectId, branch, (s, p) => {
        s.push(itemFor(p));
        to.add(s.conn);
      });
      return to;
    },
    state: (projectId, branch, mine, item) => each(projectId, branch, (s, p) => mine(p) && s.push(item)),
    size: () => subs.size,
  };
}
