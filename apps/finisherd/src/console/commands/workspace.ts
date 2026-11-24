// `finisherd workspace ls --project <dir|id> [--session <id>] [--json]` and `finisherd workspace
// gc --project <dir|id> [--session <id>] [--older <days>] [--json]` (plan 7G Task 11, Decision
// 13): a person's view of a project's agent workspace, and its garbage collection. `gc` is a
// deletion like the console's others: an interactive terminal (`CONSOLE_NEEDS_TTY` otherwise,
// before anything connects), the list (count, bytes, the first paths) and `Proceed? [y/N]`;
// then the server deletes exactly that list (`workspace.gc {list}`), skipping what changed.
import type { WorkspaceGcSuccess, WorkspaceListSuccess } from "@finisher/contracts";
import { projectArg } from "../../agent/console.ts";
import { valueOf } from "../client.ts";
import { ask, proceed, requireTty } from "../confirm.ts";
import { has, one, onlyFlags, usage } from "../format.ts";
import { safe } from "../safe.ts";
import { type CommandContext, withConnection } from "./context.ts";

const MIB = 2 ** 20;
const size = (bytes: number): string => (bytes >= MIB ? `${(bytes / MIB).toFixed(1)} MiB` : `${bytes} bytes`);

async function projectOf(ctx: CommandContext, what: string): Promise<string> {
  const p = one(ctx.args, "project");
  if (p === undefined) usage(`workspace ${what} needs --project <dir|id>`);
  return projectArg(p);
}

export async function workspace(ctx: CommandContext): Promise<number> {
  const [sub, ...more] = ctx.args.words;
  if (more.length > 0) usage(`workspace ${sub ?? ""} takes no more words`);
  if (sub === "ls") return ls(ctx);
  if (sub === "gc") return gc(ctx);
  return usage(sub === undefined ? "workspace needs a command: ls or gc" : `unknown workspace command: ${sub}`);
}

async function ls(ctx: CommandContext): Promise<number> {
  onlyFlags(ctx.args, "workspace ls", ["project", "session", "json"]);
  const projectId = await projectOf(ctx, "ls");
  const session = one(ctx.args, "session");
  const r = await withConnection(ctx, async (c) => valueOf<WorkspaceListSuccess>(await c.call("workspace.list", { projectId, ...(session === undefined ? {} : { session }) })));
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify(r));
    return 0;
  }
  ctx.output.out(`Workspace of project ${projectId}: ${r.files.length} files${r.truncated ? " (more not shown)" : ""}`);
  for (const f of r.files) ctx.output.out(`  ${safe(f.path)}  ${size(f.size)}${f.registered ? "  registered" : ""}`);
  return 0;
}

async function gc(ctx: CommandContext): Promise<number> {
  onlyFlags(ctx.args, "workspace gc", ["project", "session", "older", "json"]);
  const projectId = await projectOf(ctx, "gc");
  const session = one(ctx.args, "session");
  const older = one(ctx.args, "older");
  const days = older === undefined ? undefined : Number(older);
  if (days !== undefined && !(Number.isFinite(days) && days >= 0)) usage("--older needs a number of days, 0 or more");
  requireTty(ctx.prompt, "workspace gc");
  const scope = { projectId, ...(session === undefined ? {} : { session }), ...(days === undefined ? {} : { olderMs: Math.round(days * 86_400_000) }) };
  const r = await withConnection(ctx, async (c) => {
    const listed = valueOf<WorkspaceGcSuccess>(await c.call("workspace.gc", { ...scope, dryRun: true }));
    const count = listed.list.count ?? 0;
    if (count === 0) return listed;
    const shown = (listed.list.paths ?? []).map((p) => `  ${safe(p)}`).join("\n");
    const rest = count > (listed.list.paths?.length ?? 0) ? `\n  … and ${count - (listed.list.paths?.length ?? 0)} more` : "";
    await ask(ctx.prompt, `This deletes ${count} files (${size(listed.list.bytes ?? 0)}) from project ${projectId}'s workspace and assets; no edit uses them:\n${shown}${rest}`, proceed, "workspace.gc");
    return valueOf<WorkspaceGcSuccess>(await c.call("workspace.gc", { ...scope, list: listed.list }));
  });
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify(r));
    return 0;
  }
  if (r.dryRun === true) {
    ctx.output.out("Nothing to delete.");
    return 0;
  }
  ctx.output.out(`Deleted ${r.deleted.length} files (${size(r.bytes)})${r.skipped.length === 0 ? "" : `; ${r.skipped.length} skipped (changed or in use since the listing)`}.`);
  return 0;
}
