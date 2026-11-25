// `finisherd models ls [--json]`, `finisherd models fetch <model>...` and `finisherd models rm
// <model>...` (plan 8C Task 13, Decisions 10 and 11): the models enabled plugins name, with
// their size, licence, attribution and state; a fetch now (what `MODEL_MISSING`'s fix names when
// `analysis.models.autoFetch` is off); and removal, which is the owner's (`plugin.admin`,
// human-only: a terminal and a `y`), refused while a stage or a job uses the model.
import type { ModelInfo } from "@finisher/core-types";
import { valueOf } from "../client.ts";
import { confirmed, proceed, requireTty } from "../confirm.ts";
import { has, onlyFlags, usage } from "../format.ts";
import { type CommandContext, withConnection } from "./context.ts";

const MIB = 2 ** 20;
const size = (bytes: number): string => (bytes >= 1024 * MIB ? `${(bytes / (1024 * MIB)).toFixed(2)} GiB` : `${(bytes / MIB).toFixed(1)} MiB`);

function line(m: ModelInfo): string {
  const state = m.state === undefined ? "not fetched" : m.state === "fetching" ? `fetching ${size(m.received)} of ${size(m.bytes)}` : m.state;
  const by = m.plugins.length === 0 ? "no enabled plugin" : m.plugins.join(", ");
  return `${m.id}  ${size(m.bytes)}  ${m.licence}  ${state}  (${by})${m.attribution === undefined ? "" : `\n    ${m.attribution}`}`;
}

export async function models(ctx: CommandContext): Promise<number> {
  const [sub, ...names] = ctx.args.words;
  if (sub === "ls") {
    if (names.length > 0) usage("models ls takes no arguments");
    onlyFlags(ctx.args, "models ls", ["json"]);
    const r = await withConnection(ctx, async (c) => valueOf<{ models: ModelInfo[] }>(await c.call("models.list", {})));
    if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(r));
    else if (r.models.length === 0) ctx.output.out("No models: no enabled plugin names one.");
    else for (const m of r.models) ctx.output.out(line(m));
    return 0;
  }
  if (sub !== "fetch" && sub !== "rm") return usage(sub === undefined ? "models needs a command: ls, fetch or rm" : `unknown models command: ${sub}`);
  if (names.length === 0) usage(`models ${sub} needs at least one model id`);
  onlyFlags(ctx.args, `models ${sub}`, ["json"]);
  if (sub === "fetch") {
    const r = await withConnection(ctx, async (c) => valueOf<{ models: ModelInfo[] }>(await c.call("models.fetch", { models: names })));
    if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(r));
    else for (const m of r.models) ctx.output.out(line(m));
    return 0;
  }
  requireTty(ctx.prompt, "models rm");
  const r = await withConnection(ctx, (c) =>
    confirmed<{ removedModels: string[] }>(c, ctx.prompt, `This deletes the files of ${names.join(", ")}; an analysis that needs them fetches them again.`, proceed, "models.rm", { models: names }),
  );
  ctx.output.out(has(ctx.args, "json") ? JSON.stringify(r) : `Removed ${r.removedModels.join(", ")}.`);
  return 0;
}
