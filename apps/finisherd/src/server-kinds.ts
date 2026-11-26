// The job kinds the server registers, in their order (out of `main.ts`): the code plugins'
// family and plugin commands (sp8b Tasks 4, 5, 9), the `media` family and its kinds
// (`registerMediaKinds`, with the media wiring's state), a test build's own, the `library`
// family, and arch D40's `media.hash`, which runs on the `library` family and so follows it.
import type { KindRegistry, KindSpec } from "./jobs/kinds.ts";
import type { MediaKindDeps } from "./jobs/kinds/media.look.ts";
import { registerMediaKinds } from "./jobs/kinds/media.register.ts";
import { mediaHashKind, type MediaWiring } from "./media/wiring.ts";

export interface ServerKindDeps {
  readonly plugins: { register(r: KindRegistry): void };
  readonly pluginCommand: KindSpec;
  readonly media: Pick<MediaWiring, "kindDeps" | "svgChecks" | "templateChecks" | "templateJobs" | "renderHooks" | "exportsSwept" | "shaderCache" | "hashKindDeps" | "mediaProbes">;
  /** The `media` family's server-side reads (the rest is the media wiring's). */
  readonly mediaKinds: Pick<MediaKindDeps, "serverData" | "projects" | "credentials" | "libraryRoots" | "looked" | "framesHeld">;
  /** A test build's own kinds (`jobs.register`). */
  readonly extra?: ((r: KindRegistry) => void) | undefined;
  readonly libraries: { register(r: KindRegistry): void };
}

/** The engine's `register`: every kind of the server, in order. */
export function serverKinds(d: ServerKindDeps): (r: KindRegistry) => void {
  const { media } = d;
  return (r) => {
    d.plugins.register(r);
    r.registerKind(d.pluginCommand);
    registerMediaKinds(r, {
      ...d.mediaKinds,
      proxy: media.kindDeps,
      svgChecks: media.svgChecks,
      templateChecks: media.templateChecks,
      templateJobs: media.templateJobs,
      renderHooks: media.renderHooks,
      exportsSwept: media.exportsSwept,
      mediaProbes: media.mediaProbes,
      ...(media.shaderCache === undefined ? {} : { shaderCache: media.shaderCache }),
    });
    d.extra?.(r);
    d.libraries.register(r);
    r.registerKind(mediaHashKind(media.hashKindDeps));
  };
}
