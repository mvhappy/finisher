// Action references (plan 8K Task 10; first-class spec §5.4, §5.14, §5.15): the server's record of
// every action of every surface it rendered to a connection, by an opaque 128-bit id the client
// holds. The record is the write: its connection, its origin (a person, or an agent through the
// reveal or card the surface came from), the plugin as rendered (version, tree, grants), the
// command and the arguments bound at render, the gesture inputs it declares, the project and
// branch, and the revision and history generation it was rendered at. Nothing a request sends
// replaces any of it.
//
// - **Retention.** One group per connection and surface (a pane or status item, the plugin's menus,
//   tools and keybindings, a card, a panel instance); a group keeps its last `ACTION_RENDERS_KEPT`
//   renders, and a fifth ends the oldest's references. A connection keeps at most
//   `GROUPS_PER_CONNECTION` groups (the least recently rendered goes, its references ended), and a
//   render mints at most `MAX_ACTIONS_PER_RENDER` references.
// - **Ending.** A connection's close ends all of its references; the gate ends one lazily when it
//   finds the plugin disabled, updated or regranted, the surface withdrawn or the branch rewound
//   past it (`confirm.ts`). An ended reference is remembered (its connection only) so it answers
//   `ended`, not `unknown`, up to `ENDED_KEPT` of them (oldest first out): no map here grows
//   without bound.
import { randomBytes } from "node:crypto";
import type { UiActionRef } from "@finisher/core-types";

/** How many renders of one surface on one connection keep their references (`fin_plugin_api` `ACTION_RENDERS_KEPT`). */
export const ACTION_RENDERS_KEPT = 4;
/** The most references one render mints (`fin_plugin_api` `MAX_ACTIONS_PER_RENDER`). */
export const MAX_ACTIONS_PER_RENDER = 256;
/** The most surfaces a connection holds references for at once. */
export const GROUPS_PER_CONNECTION = 64;
/** How many ended references still answer `ended` (beyond them, `unknown`). */
export const ENDED_KEPT = 4096;

/** Who a write from the reference comes from, by the server's record (never a request's word). */
export type ActionOrigin = { readonly kind: "person" } | { readonly kind: "agent"; readonly via: "reveal" | "card" };

/** Where the references were minted: a surface, the plugin's menus, tools and keybindings, a card, a panel instance (Task 17). */
export type ActionSource =
  | { readonly kind: "pane" | "statusItem"; readonly id: string }
  | { readonly kind: "menus" }
  | { readonly kind: "card"; readonly job: string }
  | { readonly kind: "instance"; readonly instance: string };

/** A gesture input an action declares: set at `pointer` in the command's arguments; `ids` re-resolved on the record's branch. */
export interface ActionInput {
  readonly name: string;
  readonly pointer: string;
  readonly ids: boolean;
}

/** One action as bound at render (`action-bind.ts`). */
export interface ActionSpec {
  /** The JSON pointer of its element in `contributes.ui`. */
  readonly pointer: string;
  readonly items: ReadonlyArray<number>;
  /** The command's manifest name. */
  readonly command: string;
  /** For a panel's `doc.edit` (Task 19): the slot target the host bound the editor to. */
  readonly target?: string;
  readonly args: Readonly<Record<string, unknown>>;
  readonly inputs: ReadonlyArray<ActionInput>;
}

/** What every reference of one render shares. */
export interface MintBase {
  /** `<transport>:<client id>`. */
  readonly conn: string;
  readonly principal: { readonly kind: string; readonly id: string };
  readonly origin: ActionOrigin;
  readonly plugin: { readonly id: string; readonly version: string; readonly treeHash: string; readonly grants: string };
  readonly source: ActionSource;
  readonly projectId: string;
  /** The branch id. */
  readonly branch: string;
  readonly rev: number;
  readonly generation: unknown;
  readonly clientContext?: unknown;
}

export interface ActionRecord extends MintBase, ActionSpec {
  readonly ref: string;
}

/** A reference looked up: live, ended (and whose), or never minted / forgotten. */
export type Lookup = { readonly live: ActionRecord } | { readonly ended: { readonly conn: string } } | undefined;

const groupOf = (b: Pick<MintBase, "conn" | "plugin" | "source">): string => {
  const s = b.source;
  const tail = s.kind === "menus" ? "" : s.kind === "card" ? s.job : s.kind === "instance" ? s.instance : s.id;
  return JSON.stringify([b.conn, b.plugin.id, s.kind, tail]);
};

export function makeActionRefs(o: { readonly mintId?: () => string } = {}) {
  const mintId = o.mintId ?? (() => randomBytes(16).toString("hex"));
  const live = new Map<string, ActionRecord>();
  const ended = new Map<string, string>();
  /** Group → its renders' references, oldest first. */
  const groups = new Map<string, string[][]>();
  /** Connection → its groups, least recently rendered first. */
  const conns = new Map<string, Set<string>>();

  const endRef = (ref: string): void => {
    const r = live.get(ref);
    if (r === undefined) return;
    live.delete(ref);
    ended.delete(ref);
    ended.set(ref, r.conn);
    while (ended.size > ENDED_KEPT) ended.delete(ended.keys().next().value as string);
  };
  const dropGroup = (conn: string, g: string): void => {
    for (const render of groups.get(g) ?? []) for (const ref of render) endRef(ref);
    groups.delete(g);
    conns.get(conn)?.delete(g);
  };

  return {
    /** One render's references (module docs): each spec's, in order, up to `MAX_ACTIONS_PER_RENDER`. */
    mint(base: MintBase, specs: ReadonlyArray<ActionSpec>): UiActionRef[] {
      const g = groupOf(base);
      const mine = conns.get(base.conn) ?? new Set<string>();
      conns.set(base.conn, mine);
      // Most recently rendered last; a connection past its groups loses its least recent.
      mine.delete(g);
      mine.add(g);
      while (mine.size > GROUPS_PER_CONNECTION) dropGroup(base.conn, mine.values().next().value as string);
      const renders = groups.get(g) ?? [];
      groups.set(g, renders);
      const out: UiActionRef[] = [];
      const refs: string[] = [];
      for (const spec of specs.slice(0, MAX_ACTIONS_PER_RENDER)) {
        const ref = mintId();
        live.set(ref, { ...base, ...spec, ref });
        refs.push(ref);
        out.push({ actionRef: ref, pointer: spec.pointer, command: spec.command, ...(spec.items.length === 0 ? {} : { items: [...spec.items] }), ...(spec.inputs.length === 0 ? {} : { inputs: spec.inputs.map((i) => i.name) }) });
      }
      renders.push(refs);
      while (renders.length > ACTION_RENDERS_KEPT) for (const ref of renders.shift()!) endRef(ref);
      return out;
    },
    get(ref: string): Lookup {
      const r = live.get(ref);
      if (r !== undefined) return { live: r };
      const c = ended.get(ref);
      return c === undefined ? undefined : { ended: { conn: c } };
    },
    /** Ends `ref` (the gate found it stale). */
    end: endRef,
    /** Ends every reference of `conn`'s `source` group for `plugin` (a surface withdrawn, an instance closed). */
    withdraw(conn: string, plugin: string, source: ActionSource): void {
      dropGroup(conn, groupOf({ conn, plugin: { id: plugin, version: "", treeHash: "", grants: "" }, source }));
    },
    /** The connection closed: all of its references end. */
    closeConnection(conn: string): void {
      for (const g of [...(conns.get(conn) ?? [])]) dropGroup(conn, g);
      conns.delete(conn);
    },
    /** The live reference `conn`'s panel `instance` holds for `command` (or a `doc.edit` `target`): Task 17's `plugin.ui.call` resolves to it. */
    ofInstance(conn: string, instance: string, want: { readonly command: string } | { readonly target: string }): ActionRecord | undefined {
      for (const r of live.values()) {
        if (r.conn !== conn || r.source.kind !== "instance" || r.source.instance !== instance) continue;
        if ("command" in want ? r.target === undefined && r.command === want.command : r.target === want.target) return r;
      }
      return undefined;
    },
    /** Counts, for the memory-bound tests. */
    sizes: () => ({ live: live.size, ended: ended.size, groups: groups.size, connections: conns.size }),
  };
}

export type ActionRefs = ReturnType<typeof makeActionRefs>;
