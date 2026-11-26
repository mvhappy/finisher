// A configured hook as `agent.hooks.list` shows it (7F; split from `config.ts`).
import type { HookEvent, ListedHook } from "@finisher/contracts";
import { type CommandNaming, NAMING } from "../agent/command-of.ts";
import type { ConfiguredHook } from "./config.ts";

/** The events whose `match` names commands (arch D54: old names in it are reported). */
const COMMAND_EVENTS: ReadonlySet<HookEvent> = new Set<HookEvent>(["PreCommand", "PostCommand"]);

/** A configured hook as `agent.hooks.list` shows it. */
export function listedHook(h: ConfiguredHook, applies: boolean, naming: CommandNaming = NAMING): ListedHook {
  const timeoutS = h.spec?.timeoutS ?? h.timeoutS;
  const onTimeout = h.spec?.onTimeout ?? h.onTimeout;
  return {
    layer: h.layer,
    source: h.source,
    id: h.id,
    event: h.event,
    applies,
    ...(h.plugin === undefined ? {} : { plugin: h.plugin }),
    ...(h.spec === undefined ? {} : { run: [...h.spec.run] }),
    ...(h.spec?.match === undefined ? {} : { match: h.spec.match }),
    ...(h.spec?.file === undefined ? {} : { file: h.spec.file }),
    ...(h.spec?.principals === undefined ? {} : { principals: h.spec.principals }),
    ...(h.spec?.fin === undefined ? {} : { fin: h.spec.fin }),
    ...(timeoutS === undefined ? {} : { timeoutS }),
    ...(onTimeout === undefined ? {} : { onTimeout }),
    ...(h.spec?.match === undefined || !COMMAND_EVENTS.has(h.event) ? {} : naming.renameOf(h.spec.match)),
  };
}
