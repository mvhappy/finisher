// `finisherd folder map <id> <dir>` (arch D40, #641; `media.folder.map`): the owner maps a
// linked folder, by the id the records name it with, to a folder on this server, or moves a
// known one there (every asset under it follows). As `library add`, it changes what the server
// reads originals from, so it needs a terminal and a `y` (owner decision of 2026-11-08 for the
// libraries); the server audits it (`media.folder.map {folderId, moved?}`). A linked folder is
// not scanned or indexed and grants nothing; `fin asset relink` and the projects name it by id.
import { resolve } from "node:path";
import type { MediaFolderMapSuccess } from "@finisher/contracts";
import { confirmed, proceed, requireTty } from "../confirm.ts";
import { onlyFlags, usage } from "../format.ts";
import { safe } from "../safe.ts";
import { type CommandContext, withConnection } from "./context.ts";

export async function folder(ctx: CommandContext): Promise<number> {
  const [sub, ...rest] = ctx.args.words;
  if (sub === "map") return map(ctx, rest);
  return usage(sub === undefined ? "folder needs a command: map" : `unknown folder command: ${sub}`, "Run `finisherd help` to list the commands.");
}

async function map(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "folder map", []);
  const [id, dir, ...more] = rest;
  if (id === undefined || dir === undefined || more.length > 0) usage("folder map takes the linked folder's id and the folder on this server it maps to");
  const root = resolve(dir);
  requireTty(ctx.prompt, "folder map");
  const mapped = await withConnection(ctx, (c) =>
    // The answer as sent (its encoded form: the folder's path is `rootPath` on the wire, #571).
    confirmed<typeof MediaFolderMapSuccess.Encoded>(
      c,
      ctx.prompt,
      `This maps the linked folder ${safe(id)} to ${safe(root)} on this server (or moves it there): the files the projects record under that folder are read from here. Nothing under it is changed, scanned or indexed.`,
      proceed,
      "media.folder.map",
      { id, root },
    ),
  );
  ctx.output.out(`Mapped linked folder ${mapped.folder.id} to ${safe(mapped.folder.rootPath)}.`);
  return 0;
}
