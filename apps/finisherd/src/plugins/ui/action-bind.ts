// The actions of a plugin's surfaces as the server binds them at render (plan 8K Task 10; fc
// §5.4, §5.5, §5.12, §5.15): every edge of Decision 4 that ends in one of the plugin's own
// commands, with the arguments its bindings resolve to now and the gesture inputs a write from
// it may send. Pure: the trees are the installed manifest's (`contributes.ui`, validated), the
// state the render's document, the context what the client sent with the render.
// - A **button**'s or **drop**'s `command` in a pane's, status item's or card's tree binds each
//   argument from the state (`{state: <pointer>}`), the list item it sits in (`{item}`) or the
//   host context (`{context}`: `project.id` and `branch.id` are the host's own); a **field**
//   bound to a pending argument of that command (`{arg: {command, pointer}}`) anywhere in the same
//   tree is an input of it, named by its pointer; a drop's ids are the input `drop`.
// - A **menu entry**'s and a **tool**'s context-bound arguments are inputs (the selection when it is
//   clicked), named by the argument; `project.id` and `branch.id` are bound; ids are re-resolved
//   on the record's branch. A tool's geometry is the input named after it (`point`, `pick`,
//   `path`, `rect`, `range`). A **keybinding** runs its command with no argument.
// A shell action (`action`) and another plugin's command are not the plugin's writes: no
// reference. A live source is never bound (fc §5.13). A render's bound values all point into
// one frozen copy of its state and context (`shared`): a list of 256 rows each binding the whole
// state keeps one copy, not 256 (the gate copies a record's arguments before it sets inputs).
import type { ActionInput, ActionSpec } from "./action-ref.ts";

type Json = Readonly<Record<string, unknown>>;
type Bind = { readonly state?: string; readonly context?: string; readonly item?: string; readonly live?: string };

/** The host's own values of the context it binds, and the client's for the rest. */
export interface BindContext {
  readonly projectId: string;
  readonly branch: string;
  /** The context the client sent with the render (path → value). */
  readonly client: Readonly<Record<string, unknown>>;
}

const esc = (s: string): string => s.replaceAll("~", "~0").replaceAll("/", "~1");

/** RFC 6901 `pointer` into `doc`; `undefined` where it leads nowhere. */
export function atPointer(doc: unknown, pointer: string): unknown {
  if (pointer === "") return doc;
  if (!pointer.startsWith("/")) return undefined;
  let at: unknown = doc;
  for (const raw of pointer.slice(1).split("/")) {
    const key = raw.replaceAll("~1", "/").replaceAll("~0", "~");
    if (Array.isArray(at)) at = /^(0|[1-9][0-9]*)$/.test(key) ? at[Number(key)] : undefined;
    else if (at !== null && typeof at === "object") at = Object.hasOwn(at, key) ? (at as Json)[key] : undefined;
    else return undefined;
  }
  return at;
}

/**
 * A copy of `doc` with `value` at `pointer` (objects created on the way; `undefined` when an
 * array index is not one, or a key is `__proto__`: only own properties are followed or set).
 */
export function withPointer(doc: Json, pointer: string, value: unknown): Record<string, unknown> | undefined {
  const keys = pointer.slice(1).split("/").map((k) => k.replaceAll("~1", "/").replaceAll("~0", "~"));
  if (keys.includes("__proto__")) return undefined;
  const root: Record<string, unknown> = structuredClone(doc) as Record<string, unknown>;
  let at: Record<string, unknown> | unknown[] = root;
  for (const [i, key] of keys.entries()) {
    const last = i === keys.length - 1;
    if (Array.isArray(at)) {
      if (!/^(0|[1-9][0-9]*)$/.test(key) || Number(key) > at.length) return undefined;
      if (last) at[Number(key)] = value;
      else at = (at[Number(key)] ??= {}) as Record<string, unknown>;
    } else if (last) at[key] = value;
    else {
      const next = Object.hasOwn(at, key) ? at[key] : undefined;
      at = (next !== null && typeof next === "object" ? next : (at[key] = {})) as Record<string, unknown>;
    }
  }
  return root;
}

/** `v` with everything in it frozen. */
function frozen<T>(v: T): T {
  if (v !== null && typeof v === "object" && !Object.isFrozen(v)) {
    for (const x of Object.values(v)) frozen(x);
    Object.freeze(v);
  }
  return v;
}

/** One frozen copy of a render's state and context, which every action's bound values point into. */
function shared(doc: unknown, ctx: BindContext): { readonly doc: unknown; readonly ctx: BindContext } {
  return { doc: frozen(structuredClone(doc)), ctx: { ...ctx, client: frozen(structuredClone(ctx.client)) } };
}

/**
 * The ids of `ids` that `project` (a branch's project as its snapshot reads) does not hold, in
 * order: its entities' ids as `fin_core` `Project::entity_ids` lists them, looked up in the
 * snapshot's own objects (nothing serialized).
 */
export function missingIds(project: unknown, ids: ReadonlyArray<string>): string[] {
  const want = new Set(ids);
  const field = (o: unknown, k: string): unknown => (o !== null && typeof o === "object" && Object.hasOwn(o, k) ? (o as Json)[k] : undefined);
  const list = (o: unknown, k: string): ReadonlyArray<unknown> => {
    const v = field(o, k);
    return Array.isArray(v) ? v : [];
  };
  const has = (v: unknown): void => void (typeof v === "string" && want.delete(v));
  const each = (o: unknown, k: string): void => list(o, k).forEach((x) => has(field(x, "id")));
  for (const tl of list(project, "timelines")) {
    has(field(tl, "id"));
    each(tl, "markers");
    for (const tr of list(tl, "tracks")) {
      has(field(tr, "id"));
      each(tr, "transitions");
      for (const it of list(tr, "items")) {
        has(field(it, "id"));
        each(it, "effects");
        each(it, "masks");
        has(field(it, "link"));
        const kf = field(it, "keyframes");
        if (kf !== null && typeof kf === "object") for (const l of Object.values(kf)) if (Array.isArray(l)) for (const k of l) has(field(k, "id"));
      }
    }
  }
  for (const k of ["bins", "assets", "styles"]) {
    const m = field(project, k);
    if (m !== null && typeof m === "object" && !Array.isArray(m)) for (const key of Object.keys(m)) want.delete(key);
  }
  return ids.filter((i) => want.has(i));
}

/** The plugin's own command a call names (`name` or `plugin:<id>/<name>`); `undefined` for another plugin's. */
export function ownCommand(plugin: string, name: string | undefined): string | undefined {
  if (name === undefined) return undefined;
  if (!name.startsWith("plugin:")) return name;
  const prefix = `plugin:${plugin}/`;
  return name.startsWith(prefix) ? name.slice(prefix.length) : undefined;
}

function bound(b: Bind, doc: unknown, item: unknown, ctx: BindContext): unknown {
  if (b.state !== undefined) return atPointer(doc, b.state);
  if (b.item !== undefined) return atPointer(item, b.item);
  if (b.context === "project.id") return ctx.projectId;
  if (b.context === "branch.id") return ctx.branch;
  if (b.context !== undefined) return ctx.client[b.context];
  return undefined;
}

/** A call's bound arguments: values of the render's shared copy (`shared`), never copied again. */
function bindArgs(args: Readonly<Record<string, Bind>> | undefined, doc: unknown, item: unknown, ctx: BindContext): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [k, b] of Object.entries(args ?? {})) {
    const v = bound(b, doc, item, ctx);
    if (v !== undefined) out[k] = v;
  }
  return out;
}

/** The pending-argument fields of a tree, by command: each an input named by its pointer. */
function fieldInputs(tree: ReadonlyArray<unknown>): Map<string, ActionInput[]> {
  const out = new Map<string, ActionInput[]>();
  const walk = (e: unknown): void => {
    if (e === null || typeof e !== "object") return;
    const el = e as Json;
    const target = (el["bind"] as { arg?: { command?: string; pointer?: string } } | undefined)?.arg;
    if (el["type"] === "field" && target?.command !== undefined && target.pointer !== undefined) {
      const list = out.get(target.command) ?? [];
      if (!list.some((i) => i.name === target.pointer)) list.push({ name: target.pointer, pointer: target.pointer, ids: false });
      out.set(target.command, list);
    }
    for (const c of (el["children"] as unknown[] | undefined) ?? []) walk(c);
    walk(el["item"]);
    walk(el["empty"]);
  };
  for (const e of tree) walk(e);
  return out;
}

/**
 * The actions of a declarative tree (a pane's, a card's) at `base` (its pointer in
 * `contributes.ui`), its `{state}` bindings read from `doc`.
 */
export function treeActions(plugin: string, base: string, tree: ReadonlyArray<unknown>, state: unknown, context: BindContext): ActionSpec[] {
  const { doc, ctx } = shared(state, context);
  const fields = fieldInputs(tree);
  const out: ActionSpec[] = [];
  const walk = (e: unknown, at: string, item: unknown, items: number[]): void => {
    if (e === null || typeof e !== "object") return;
    const el = e as Json;
    const call = el["command"] as { name?: string; args?: Record<string, Bind> } | undefined;
    if ((el["type"] === "button" || el["type"] === "drop") && call !== undefined) {
      const command = ownCommand(plugin, call.name);
      if (command !== undefined) {
        const inputs = [...(fields.get(call.name ?? "") ?? []), ...(command !== call.name ? (fields.get(command) ?? []) : [])];
        if (el["type"] === "drop") inputs.push({ name: "drop", pointer: "/drop", ids: true });
        out.push({ pointer: `${at}/command`, items, command, args: bindArgs(call.args, doc, item, ctx), inputs });
      }
    }
    for (const [i, c] of ((el["children"] as unknown[] | undefined) ?? []).entries()) walk(c, `${at}/children/${i}`, item, items);
    if (el["type"] === "list") {
      const list = bound(el["items"] as Bind, doc, item, ctx);
      if (Array.isArray(list)) for (const [i, it] of list.entries()) walk(el["item"], `${at}/item`, it, [...items, i]);
    }
  };
  for (const [i, e] of tree.entries()) walk(e, `${base}/${i}`, undefined, []);
  return out;
}

/** A status item's command (`contributes.ui/surfaces/statusItems/<index>/command`). */
export function statusItemActions(plugin: string, index: number, item: Json, state: unknown, context: BindContext): ActionSpec[] {
  const call = item["command"] as { name?: string; args?: Record<string, Bind> } | undefined;
  const command = ownCommand(plugin, call?.name);
  if (call === undefined || command === undefined) return [];
  const { doc, ctx } = shared(state, context);
  return [{ pointer: `/surfaces/statusItems/${index}/command`, items: [], command, args: bindArgs(call.args, doc, undefined, ctx), inputs: [] }];
}

/** A menu entry's or tool's arguments: `project.id` and `branch.id` bound, every other context path an input (ids re-resolved). */
function contextArgs(args: Readonly<Record<string, Bind>> | undefined, ctx: BindContext): { readonly args: Record<string, unknown>; readonly inputs: ActionInput[] } {
  const out: Record<string, unknown> = {};
  const inputs: ActionInput[] = [];
  for (const [k, b] of Object.entries(args ?? {})) {
    if (b.context === "project.id" || b.context === "branch.id") out[k] = bound(b, undefined, undefined, ctx);
    else if (b.context !== undefined) inputs.push({ name: k, pointer: `/${esc(k)}`, ids: b.context === "selection.ids" });
  }
  return { args: out, inputs };
}

/** A tool's geometry argument (fin-plugin-api `Gesture::geometry`). */
function geometry(gesture: unknown, on: unknown): string | undefined {
  if (gesture === "point") return "point";
  if (gesture === "pick") return "pick";
  if (on === "preview") return gesture === "drag" || gesture === "path" ? "path" : gesture === "rect" ? "rect" : undefined;
  return gesture === "drag" || gesture === "range" ? "range" : undefined;
}

/** The plugin's menu entries, tools' commits and keybindings (`plugin.ui.actions`). */
export function menuActions(plugin: string, ui: Json | undefined, ctx: BindContext): ActionSpec[] {
  const out: ActionSpec[] = [];
  for (const [i, m] of ((ui?.["menus"] as Json[] | undefined) ?? []).entries()) {
    const command = ownCommand(plugin, m["command"] as string | undefined);
    if (command === undefined) continue;
    const { args, inputs } = contextArgs(m["args"] as Record<string, Bind> | undefined, ctx);
    out.push({ pointer: `/menus/${i}`, items: [], command, args, inputs });
  }
  for (const [i, t] of ((ui?.["tools"] as Json[] | undefined) ?? []).entries()) {
    const commit = t["commit"] as { command?: string; args?: Record<string, Bind> } | undefined;
    const command = ownCommand(plugin, commit?.command);
    if (command === undefined) continue;
    const { args, inputs } = contextArgs(commit?.args, ctx);
    const g = geometry(t["gesture"], t["on"]);
    if (g !== undefined) inputs.unshift({ name: g, pointer: `/${g}`, ids: g === "pick" });
    out.push({ pointer: `/tools/${i}/commit`, items: [], command, args, inputs });
  }
  for (const [i, k] of ((ui?.["keybindings"] as Json[] | undefined) ?? []).entries()) {
    const command = ownCommand(plugin, k["command"] as string | undefined);
    if (command !== undefined) out.push({ pointer: `/keybindings/${i}`, items: [], command, args: {}, inputs: [] });
  }
  return out;
}
