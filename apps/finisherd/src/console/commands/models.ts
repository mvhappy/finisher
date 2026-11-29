// `finisherd models ls [--json]`, `finisherd models fetch <model>...`, `finisherd models rm
// <model>...` and `finisherd models choose <model> [--off] [--plugin <id>]` (plan 8C Task 13,
// Decisions 10 and 11; Task 29): the models enabled plugins name, with the languages each serves,
// its size, licence, attribution, whether a person chose it and its state; a fetch now (of a
// chosen model: what `MODEL_MISSING`'s fix names when `analysis.models.autoFetch` is off);
// removal, refused while a stage or a job uses the model; and the choice, which starts a chosen
// model's download (`--off` takes it back; its files stay). Removal and the choice are the
// owner's (`plugin.admin`, human-only: a terminal and a `y`).
import type { ModelInfo } from "@finisher/core-types";
import { valueOf } from "../client.ts";
import { confirmed, proceed, requireTty } from "../confirm.ts";
import { has, one, onlyFlags, usage } from "../format.ts";
import { type CommandContext, withConnection } from "./context.ts";

const MIB = 2 ** 20;
const size = (bytes: number): string => (bytes >= 1024 * MIB ? `${(bytes / (1024 * MIB)).toFixed(2)} GiB` : `${(bytes / MIB).toFixed(1)} MiB`);

function line(m: ModelInfo): string {
  const state = m.state === undefined ? "not fetched" : m.state === "fetching" ? `fetching ${size(m.received)} of ${size(m.bytes)}` : m.state;
  const by = m.plugins.length === 0 ? "no enabled plugin" : m.plugins.join(", ");
  const languages = m.languages == null ? "all languages" : m.languages.join(" ");
  return `${m.chosen ? "[x]" : "[ ]"} ${m.id}  ${languages}  ${size(m.bytes)}  ${m.licence}  ${state}  (${by})${m.attribution === undefined ? "" : `\n    ${m.attribution}`}`;
}

/** `models choose`: the plugin naming the model (`--plugin`, or the only one), then the choice with a `y`. */
async function choose(ctx: CommandContext, names: ReadonlyArray<string>): Promise<number> {
  if (names.length !== 1) usage("models choose takes one model id");
  onlyFlags(ctx.args, "models choose", ["off", "plugin", "json"]);
  const name = names[0]!;
  const chosen = !has(ctx.args, "off");
  requireTty(ctx.prompt, "models choose");
  const r = await withConnection(ctx, async (c) => {
    const listed = valueOf<{ models: ModelInfo[] }>(await c.call("models.list", {})).models.filter((m) => m.id === name || m.sha256 === name);
    const plugins = [...new Set(listed.flatMap((m) => m.plugins))];
    const plugin = one(ctx.args, "plugin") ?? (plugins.length === 1 ? plugins[0] : undefined);
    if (plugin === undefined) usage(plugins.length === 0 ? `no enabled plugin names a model ${name}` : `${name} is named by ${plugins.join(", ")}: say which with --plugin`, "finisherd models ls");
    const m = listed[0];
    const what = chosen
      ? `This chooses ${name} for ${plugin}${m === undefined ? "" : ` (${size(m.bytes)}, ${m.licence})`} and downloads it now; analyses then use it.`
      : `This takes back the choice of ${name} for ${plugin}: analyses stop using it; its files stay (finisherd models rm deletes them).`;
    return confirmed<{ model: ModelInfo }>(c, ctx.prompt, what, proceed, "models.choose", { plugin, model: name, chosen });
  });
  ctx.output.out(has(ctx.args, "json") ? JSON.stringify(r) : line(r.model));
  return 0;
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
  if (sub === "choose") return choose(ctx, names);
  if (sub !== "fetch" && sub !== "rm") return usage(sub === undefined ? "models needs a command: ls, fetch, choose or rm" : `unknown models command: ${sub}`);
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
