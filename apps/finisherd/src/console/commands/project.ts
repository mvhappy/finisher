// `finisherd project list [--json]` (#318), `finisherd project takeover <dir|projectId> [--branch <b>] --confirm` and `finisherd project open <dir>
// --relocate` (spec §4.6): a person's decisions about a project's lease and where it lives;
// `finisherd project trust <dir|id>` (sub-project 7B, `agent/console-rules.ts`): its rules file.
// All need a terminal and a confirmation (owner decision of 2026-11-08): a takeover the project
// id's first 8 characters typed back, a relocation the folder's name; trust as `projectTrust` says.
import { basename, isAbsolute, resolve } from "node:path";
import type { ProjectListEntry } from "@finisher/contracts";
import { consoleError, valueOf } from "../client.ts";
import { safe } from "../safe.ts";
import { confirmed, requireTty, typeName } from "../confirm.ts";
import { has, one, onlyFlags, usage } from "../format.ts";
import { projectTrust } from "../../agent/console-rules.ts";
import { type CommandContext, withConnection } from "./context.ts";

/** A folder rather than a project id: a path (with a separator, or `.`/`..`). */
const isPath = (s: string) => isAbsolute(s) || s.includes("/") || s.includes("\\") || s === "." || s === "..";

export async function project(ctx: CommandContext): Promise<number> {
  const [sub, target, ...more] = ctx.args.words;
  if (sub === "list") return list(ctx, ctx.args.words.length > 1);
  if (target === undefined || more.length > 0) usage(`project ${sub ?? ""} needs one folder or project id`.replace("  ", " "));
  if (sub === "takeover") return takeover(ctx, target);
  if (sub === "open") return open(ctx, target);
  if (sub === "trust") return projectTrust(ctx, target);
  return usage(sub === undefined ? "project needs a command" : `unknown project command: ${sub}`);
}

/** `project list [--json]` (arch D50, #318): the projects this server knows, newest first. */
async function list(ctx: CommandContext, extra: boolean): Promise<number> {
  onlyFlags(ctx.args, "project list", ["json"]);
  if (extra) usage("project list takes no arguments");
  const { projects } = await withConnection(ctx, async (c) => valueOf<{ projects: ProjectListEntry[] }>(await c.call("project.list", {})));
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify({ projects }));
    return 0;
  }
  if (projects.length === 0) ctx.output.out("No projects yet.");
  for (const p of projects) {
    const state = p.open ? "open" : p.available ? "closed" : "missing";
    ctx.output.out(`${p.projectId}  ${state}  ${safe(p.name ?? "(no name)")}${p.dir === undefined ? "" : `  ${safe(p.dir)}`}`);
  }
  return 0;
}

async function takeover(ctx: CommandContext, target: string): Promise<number> {
  onlyFlags(ctx.args, "project takeover", ["confirm", "branch"]);
  // The lease taken over (U2 stage 3 Task 12): an id, a name or `<name>#<id>`; default `main`.
  const ref = one(ctx.args, "branch") ?? "main";
  if (ref === "") usage("--branch needs a branch: an id, a name or <name>#<id>");
  if (!has(ctx.args, "confirm")) usage("project takeover here confirms the takeover: add --confirm", "Without --confirm, the fin command takes over a project whose holder has stopped.");
  requireTty(ctx.prompt, "project takeover");
  const status = await withConnection(ctx, async (c) => {
    // A folder is opened (or attached to) first, for its project id.
    const projectId = isPath(target) ? valueOf<{ projectId: string }>(await c.call("project.open", { dir: resolve(target) })).projectId : target;
    // Resolved before anything is asked: an unknown or ambiguous name is refused first.
    const listed = valueOf<{ branches: ReadonlyArray<ListedBranch> }>(await c.call("branch.list", { projectId, all: true })).branches;
    const { id: branch, name } = branchOf(listed, ref);
    return confirmed(
      c,
      ctx.prompt,
      `This makes this server the writer of branch ${safe(name)} (${safe(branch)}) of project ${projectId}, even if another one still holds it. Make sure nothing else is editing it.`,
      typeName("project id's first 8 characters", projectId.slice(0, 8)),
      "project.takeover",
      { projectId, confirm: true, branch },
    );
  });
  ctx.output.out(JSON.stringify(status));
  return 0;
}

type ListedBranch = { readonly id: string; readonly name: string; readonly display?: string; readonly state: string };

/** ASCII case folding only, as the store's `eq_ignore_ascii_case` (`Ä` is not `ä`). */
const asciiEq = (a: string, b: string) => a.length === b.length && a.replace(/[A-Z]/g, (c) => c.toLowerCase()) === b.replace(/[A-Z]/g, (c) => c.toLowerCase());

/**
 * The branch `ref` names in `listed` (`branch.list` with `all`), as the store resolves one
 * (fin-core `BranchIndex::resolve` and `ambiguity`): its id; `<name>#<id>` (any state, nothing
 * else when no branch is it); or the name exactly one branch not archived holds, merged ones
 * included, ASCII case folded. Several holders are `BRANCH_AMBIGUOUS` (spec 4 §4.9.1), none
 * `BRANCH_NOT_FOUND`.
 */
export function branchOf(listed: ReadonlyArray<ListedBranch>, ref: string): { id: string; name: string } {
  const notFound = () => consoleError("BRANCH_NOT_FOUND", `no branch ${JSON.stringify(ref)}`, { branch: ref }, "fin branch ls --all lists the branches (an archived one by id or <name>#<id>)");
  const byId = listed.find((b) => b.id === ref);
  if (byId !== undefined) return { id: byId.id, name: byId.name };
  const hash = ref.lastIndexOf("#");
  if (hash >= 0) {
    const named = listed.find((b) => b.id === ref.slice(hash + 1) && asciiEq(b.name, ref.slice(0, hash)));
    if (named === undefined) throw notFound();
    return { id: named.id, name: named.name };
  }
  const holders = listed.filter((b) => b.state !== "archived" && asciiEq(b.name, ref));
  if (holders.length > 1) {
    const candidates = holders.map((b) => `${b.name}#${b.id}`);
    throw consoleError("BRANCH_AMBIGUOUS", `several branches are named ${JSON.stringify(ref)}`, { branch: ref, candidates }, `name one as <name>#<id>: ${candidates.join(", ")}`);
  }
  const found = holders[0];
  if (found === undefined) throw notFound();
  return { id: found.id, name: found.name };
}

async function open(ctx: CommandContext, target: string): Promise<number> {
  onlyFlags(ctx.args, "project open", ["relocate"]);
  if (!has(ctx.args, "relocate")) usage("project open here confirms a move: add --relocate", "Without --relocate, the fin command opens a project.");
  if (!isPath(target)) usage("project open --relocate needs the project's folder");
  const dir = resolve(target);
  requireTty(ctx.prompt, "project open --relocate");
  const ref = await withConnection(ctx, (c) =>
    confirmed<{ projectId: string }>(
      c,
      ctx.prompt,
      `This tells the server the project now lives at ${dir}, and that the old folder is no longer it.`,
      typeName("folder's name", basename(dir)),
      "project.open",
      { dir, relocate: true },
    ),
  );
  ctx.output.out(`Project ${ref.projectId} opened at ${dir}.`);
  // 6E Task 28: the originals that changed on disk, with what differs (best effort: a server
  // without the refresh, or a read that fails, lists nothing).
  const changed = await withConnection(ctx, async (c) => valueOf<MediaRefreshListing>(await c.call("media.refresh", { projectId: ref.projectId, branch: "main", all: true, dryRun: true }))).catch(() => undefined);
  for (const line of changedLines(changed)) ctx.output.out(line);
  return 0;
}

interface MediaRefreshListing {
  readonly assets: ReadonlyArray<{ readonly asset: string; readonly differs?: Record<string, { readonly from: unknown; readonly to: unknown }>; readonly auto?: boolean; readonly refused?: { readonly notice: string } }>;
}

const shown = (v: unknown): string => (v !== null && typeof v === "object" ? JSON.stringify(v) : String(v));

/** One line per changed original: what differs, and what refreshing it takes (`fin asset refresh`). */
export function changedLines(listing: MediaRefreshListing | undefined): string[] {
  const assets = listing?.assets ?? [];
  if (assets.length === 0) return [];
  const lines = [`${assets.length} original(s) changed on disk:`];
  for (const a of assets) {
    const differs = Object.entries(a.differs ?? {}).map(([k, d]) => `${k} ${shown(d.from)} → ${shown(d.to)}`);
    const what = a.refused !== undefined ? `${a.refused.notice}: fin asset refresh ${a.asset} --keep` : a.auto === true ? "refreshes on its own" : `fin asset refresh ${a.asset}`;
    lines.push(safe(`  ${a.asset}: ${differs.length === 0 ? "its content" : differs.join(", ")} (${what})`));
  }
  return lines;
}
