// The file command registry (8L Task 7, Decision 1; fc §3.11): every enabled, active code
// plugin's `fileCommands`, named `plugin:<id>/<command>` in the namespace of its `commands`
// (a manifest cannot give both one name: `nameTaken`). The list is read from the installed rows
// on every ask (enabling, disabling, a crash loop or an update shows at once); each version's
// manifest is read once by the command registry (`fileCommandsOf`). `digest` = BLAKE3 of the
// list's canonical JSON, so `fin` can cache it per server.
// Decision 4: until remote ingest lands, a caller on a phone or the web (a paired device of
// platform `ios`, `android` or `web`) has no import: `imports: false` leaves imports out of its
// list and answers its run of one `PLUGIN_NOT_FOUND`, as for a name that is not listed. Export
// stays listed (and publish, from Task 10).
import type { FinError, Principal } from "@finisher/contracts";
import type { FileCommandContribution, Permission, PluginFileInfo, PluginFileList } from "@finisher/core-types";
import { blake3Hex, type PluginCommandArgs } from "@finisher/fin-node";
import { Effect } from "effect";
import { canonicalJson } from "../../agent/approvals/index.ts";
import { finError } from "../../errors.ts";
import { FILE_DEFAULT_TIMEOUT_S } from "../../jobs/kinds/plugin.file.ts";
import { type CommandRegistry, commandName, parseCommandName } from "../host/commands.ts";
import type { InstalledFull } from "../tables.ts";

/** What a caller sees of the file commands (Decision 4). */
export interface FileView {
  /** Whether imports are listed and run: `false` for a phone or web client. */
  readonly imports: boolean;
}

/** One runnable file command: what `plugin.file.list` lists, its plugin row, grants and compiled arguments. */
export interface FileEntry {
  readonly info: PluginFileInfo;
  readonly row: InstalledFull;
  readonly grants: ReadonlyArray<Permission>;
  readonly command: FileCommandContribution;
  readonly args: PluginCommandArgs;
}

export interface FileRegistryDeps {
  readonly commands: Pick<CommandRegistry, "rows" | "fileCommandsOf">;
  /** The plugin's approved grants (`PluginTables.grants`, parsed). */
  readonly grantsOf: (id: string) => ReadonlyArray<Permission>;
}

/** `PLUGIN_NOT_FOUND` for a name that is no file command this caller may run. */
export const fileNotFound = (name: string): FinError =>
  finError("PLUGIN_NOT_FOUND", `there is no file command ${name}`, { name }, "List the file commands with `fin plugin files` or `plugin.file.list`.");

const byName = (a: FileEntry, b: FileEntry): number => (a.info.name < b.info.name ? -1 : a.info.name > b.info.name ? 1 : 0);

export function makeFileRegistry(d: FileRegistryDeps) {
  const entriesOf = (row: InstalledFull): Effect.Effect<FileEntry[], FinError> =>
    Effect.map(d.commands.fileCommandsOf(row), ({ commands, args }) => {
      const grants = d.grantsOf(row.id);
      return commands.map((c): FileEntry => ({
        info: {
          name: commandName(row.id, c.name),
          plugin: `${row.id}@${row.version}`,
          command: c.name,
          title: c.title,
          direction: c.direction,
          ...(c.accepts === undefined || c.accepts === null || c.accepts.length === 0 ? {} : { accepts: [...c.accepts] }),
          ...(c.produces === undefined || c.produces === null || c.produces.length === 0 ? {} : { produces: [...c.produces] }),
          args: c.args,
          timeoutS: c.timeoutS ?? FILE_DEFAULT_TIMEOUT_S,
        },
        row,
        grants,
        command: c,
        args: args.get(c.name)!,
      }));
    });

  const shown = (e: FileEntry, view: FileView): boolean => view.imports || e.command.direction !== "import";

  /** Every file command `principal` can run, sorted by name; a plugin whose manifest fails is left out. */
  const entries = (principal: Pick<Principal, "kind">, view: FileView): Effect.Effect<FileEntry[]> =>
    Effect.map(
      Effect.forEach(d.commands.rows(principal), (r) => Effect.orElseSucceed(entriesOf(r), () => [] as FileEntry[])),
      (all) => all.flat().filter((e) => shown(e, view)).sort(byName),
    );

  /** `name`'s file command for `principal`; `PLUGIN_NOT_FOUND` when no enabled plugin it may use has it (or it is an import hidden from this caller). */
  const resolve = (principal: Pick<Principal, "kind">, name: string, view: FileView): Effect.Effect<FileEntry, FinError> =>
    Effect.gen(function* () {
      const parsed = parseCommandName(name);
      const row = parsed === undefined ? undefined : d.commands.rows(principal).find((r) => r.id === parsed.id);
      if (parsed === undefined || row === undefined) return yield* Effect.fail(fileNotFound(name));
      const all = yield* Effect.orElseSucceed(entriesOf(row), () => [] as FileEntry[]);
      const found = all.find((e) => e.info.command === parsed.command && shown(e, view));
      return found ?? (yield* Effect.fail(fileNotFound(name)));
    });

  return {
    entries,
    resolve,
    /** `plugin.file.list`: the list `principal` may run and its digest. */
    list: (principal: Pick<Principal, "kind">, view: FileView): Effect.Effect<PluginFileList> =>
      Effect.map(entries(principal, view), (es) => {
        const commands = es.map((e) => e.info);
        return { digest: blake3Hex(Buffer.from(canonicalJson(commands), "utf8")), commands };
      }),
    /** The chain's `pluginCommand` resolver for a file command: whether it writes (an import commits), `undefined` for an unknown name. */
    writes: (principal: Principal, name: string): Effect.Effect<boolean | undefined> =>
      Effect.orElseSucceed(Effect.map(resolve(principal, name, { imports: true }), (e) => e.info.direction === "import"), () => undefined),
  };
}

export type FileRegistry = ReturnType<typeof makeFileRegistry>;
