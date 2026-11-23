// Command aliases in the exported registry (arch D54, #325): one resolver for every persisted
// reference the server reads. The real registry has no alias before the first public release
// (`ALIAS_BEFORE_FIRST_RELEASE`), so these run over a synthetic one: `item.insert` was `clip.put`
// (live) and, before that, `clip.place` (retired, its id), and shares its RPC with `item.place`.
import { describe, expect, test } from "vitest";
import { idOf, namesOf, REGISTRY, type Registry, type RegistryCommand, resolveCommand } from "./registry.ts";

const row = (name: string, more: Partial<RegistryCommand> = {}): RegistryCommand => ({
  name,
  id: name,
  group: name.split(".")[0]!,
  rpcs: [],
  identity: [],
  write: false,
  mutates: false,
  composable: false,
  argKinds: {},
  ...more,
});

const FIXTURE: Registry = {
  version: 1,
  commands: [
    row("item.insert", {
      id: "clip.place",
      aliases: [
        { name: "clip.put", state: "live" },
        { name: "clip.place", state: "retired" },
      ],
      rpcs: [{ method: "tx.commit", match: { "tx.ops.*.op": "item.insert" } }],
    }),
    row("item.place", { rpcs: [{ method: "tx.commit", match: { "tx.ops.*.op": "item.insert" } }] }),
    row("plugin:<id>/<command>", { dynamic: true }),
  ],
};

describe("resolveCommand", () => {
  test("names the current command, a live alias, a retired alias and nothing", () => {
    expect(resolveCommand("item.insert", FIXTURE)).toMatchObject({ kind: "current", command: { name: "item.insert" } });
    expect(resolveCommand("clip.put", FIXTURE)).toMatchObject({ kind: "alias", command: { name: "item.insert" }, alias: { name: "clip.put", state: "live" } });
    expect(resolveCommand("clip.place", FIXTURE)).toMatchObject({ kind: "retired", command: { name: "item.insert" }, alias: { name: "clip.place", state: "retired" } });
    expect(resolveCommand("clip.gone", FIXTURE)).toEqual({ kind: "unknown" });
    // Not registry spellings: the plugin pattern row, tool and RPC names.
    for (const name of ["plugin:<id>/<command>", "tool:Bash", "rpc:tx.commit"]) expect(resolveCommand(name, FIXTURE)).toEqual({ kind: "unknown" });
  });

  test("defaults to the exported registry, where every name is current", () => {
    expect(resolveCommand("item.trim")).toMatchObject({ kind: "current", command: { name: "item.trim" } });
    expect(REGISTRY.commands.every((c) => c.dynamic === true || resolveCommand(c.name).kind === "current")).toBe(true);
  });
});

describe("namesOf and idOf", () => {
  test("every spelling of the command a name resolves to: current first, then its aliases in row order", () => {
    for (const name of ["item.insert", "clip.put", "clip.place"]) expect(namesOf(name, FIXTURE)).toEqual(["item.insert", "clip.put", "clip.place"]);
    expect(namesOf("item.place", FIXTURE)).toEqual(["item.place"]);
    expect(namesOf("clip.gone", FIXTURE)).toEqual([]);
  });

  test("the stable id of any spelling", () => {
    for (const name of ["item.insert", "clip.put", "clip.place"]) expect(idOf(name, FIXTURE)).toBe("clip.place");
    expect(idOf("item.place", FIXTURE)).toBe("item.place");
    expect(idOf("clip.gone", FIXTURE)).toBeUndefined();
    expect(idOf("render")).toBe("render");
  });
});
