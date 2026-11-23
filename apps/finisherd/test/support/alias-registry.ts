// A synthetic command registry with aliases (arch D54, #325): the real one has none before the
// first public release (`ALIAS_BEFORE_FIRST_RELEASE`). `item.insert` was `clip.put` (live) and,
// before that, `clip.place` (retired, its id); `item.place` shares its RPC and conditions;
// `batch` names any transaction of several ops; `render` is named by `media.render`.
import type { Registry, RegistryCommand } from "@finisher/contracts/registry";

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

const insert = { method: "tx.commit", match: { "tx.ops.*.op": "item.insert" } };

export const ALIAS_REGISTRY: Registry = {
  version: 1,
  commands: [
    row("item.insert", {
      id: "clip.place",
      aliases: [
        { name: "clip.put", state: "live" },
        { name: "clip.place", state: "retired" },
      ],
      rpcs: [insert],
      write: true,
    }),
    row("item.place", { rpcs: [insert], write: true }),
    row("batch", { rpcs: [{ method: "tx.commit" }], write: true }),
    row("render", { group: "read", rpcs: [{ method: "media.render" }] }),
    row("plugin:<id>/<command>", { group: "plugin-command", dynamic: true }),
  ],
};

/** A transaction of `ops` in project `p`. */
export const aliasTx = (...ops: object[]) => ({ projectId: "p", tx: { branch: "main", ops } });
