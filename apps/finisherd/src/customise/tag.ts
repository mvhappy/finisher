// The customisation service as the handlers see it (8I Task 8): what `wiring.ts` builds, provided by
// `server.ts` as `CustomiseTag`. Its own module, so `handler-ctx.ts` reads the tag without importing
// the wiring (which registers the `customise` chain and loads the native module).

import { Context, type Effect } from "effect";
import type { PluginProjects } from "../plugins/project-store.ts";
import type { ProjectFileSuggestions } from "../reviews/suggestions.ts";
import type { Enablement } from "./offered.ts";
import type { ProjectFiles } from "./project-file.ts";
import type { LayerSources } from "./sources.ts";
import type { CustomiseStore } from "./store.ts";
import type { SnapshotPack } from "./types.ts";
import type { LayerWriter } from "./write.ts";

export interface Customise {
  readonly store: CustomiseStore;
  readonly sources: LayerSources;
  /** Each project's `finisher.customise.json` against its trust (Task 8). */
  readonly projectFiles: ProjectFiles;
  /** The packs in reach server-wide (the profiles a project file may name). */
  readonly packs: () => Promise<ReadonlyArray<SnapshotPack>>;
  /** `customise.set`'s layer writes (Task 10). */
  readonly writer: LayerWriter;
  /** The server's log, at warning level (`customise.set` writes there what it withholds from a caller without `settings.admin`). */
  readonly log: (message: string) => void;
  /** What each project offers (Task 11a): commands, content and analyzers ask it; hooks never do. */
  readonly enablement: Enablement;
  /** The person's own per-project switches (`plugin.project.set`). */
  readonly people: PluginProjects;
  /** The project file's `recommend` as review items (Task 11a); absent without the reviews. */
  readonly recommendations?: ProjectFileSuggestions;
  /** The plugin layer `plugin.project.set` asks (Task 11b); absent on a server without plugin processes. */
  readonly pluginHooks?: {
    /** Whether a plugin declares a handler on a blocking event. */
    guards(id: string): boolean;
    /** Stops a plugin's processes that served a project. */
    stop(id: string, projectId: string): Effect.Effect<void>;
  };
  /** Uninstalls what the wiring installed process-wide (the analyzer offer); `server.ts` calls it after the engine closes. */
  readonly close?: () => void;
}

/** Optional in `handler-ctx.ts`: a test server may not wire customisation. */
export class CustomiseTag extends Context.Service<CustomiseTag, Customise>()("finisherd/Customise") {}
