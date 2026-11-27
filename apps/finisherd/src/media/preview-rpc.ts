// The preview engine's media RPCs (6F), out of `handlers.ts` (call-site lines only there):
// `media.thumbs` (6B-1 Task 15), `media.previewFrames` (6F Task 19, Decision 22),
// `media.svgVerdict` (6F Task 10), `media.templateVerdict` (6F Task 17), `fonts.url` (6F Task 5), and 6B-2's analysis frame feeds
// (`media.frames`, Task 16).
import type { FinError, JobOwner, Principal } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { fontsUrl, type FontUrlRequest, type FontUrlService } from "./font-url.ts";
import type { FramesService } from "./frames.ts";
import type { PreviewFramesRequest, PreviewFramesService } from "./preview-frames.ts";
import { makeSvgVerdicts, type SvgVerdictDeps, type SvgVerdictRequest } from "./svg-verdict.ts";
import { makeTemplateVerdicts, type TemplateVerdictDeps, type TemplateVerdictRequest } from "./template-verdict.ts";
import type { ThumbsRequest, ThumbsService } from "./thumbs.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

type Guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => Effect.Effect<A, FinError, R>;

export interface PreviewRpcDeps {
  readonly guard: Guard;
  readonly media: { readonly thumbs?: ThumbsService; readonly frames?: FramesService; readonly previewFrames?: PreviewFramesService; readonly fontUrls?: FontUrlService } | undefined;
  readonly registry: SvgVerdictDeps["registry"];
  readonly svgChecks: SvgVerdictDeps["checks"];
  readonly templateChecks?: TemplateVerdictDeps["checks"];
  readonly ownerOf: (options: object) => JobOwner;
  readonly principalOf: (options: object) => Principal;
}

const unserved = (what: string, feature: string) => Effect.fail(finError("SERVER_UNAVAILABLE", `${what} are not served here`, { feature }));

export function previewHandlers({ guard, media, registry, svgChecks, templateChecks, ownerOf, principalOf }: PreviewRpcDeps) {
  // One per handler layer (each transport builds its own): it keeps file hashes and check outcomes.
  const svgVerdicts = makeSvgVerdicts({ registry, checks: svgChecks });
  const templateVerdicts = makeTemplateVerdicts({ registry, checks: templateChecks });
  return {
    // Thumbnails at source times, or the filmstrip, of a video asset.
    "media.thumbs": (req: ThumbsRequest, options: object) => guard("media.thumbs", media?.thumbs === undefined ? unserved("thumbnails", "mediaThumbs") : media.thumbs.request(ownerOf(options), req)),
    // An analysis frame feed of a video asset's original (6B-2 Task 16).
    "media.frames": (req: object, options: object) => guard("media.frames", media?.frames === undefined ? unserved("frame feeds", "mediaFrames") : media.frames.request(ownerOf(options), req as never)),
    // Server-rendered preview frames, fetched with `media.url`.
    "media.previewFrames": (req: PreviewFramesRequest, options: object) =>
      guard("media.previewFrames", media?.previewFrames === undefined ? unserved("preview frames", "mediaPreviewFrames") : media.previewFrames.request(ownerOf(options), req)),
    // The verdict of an SVG asset's current bytes, for a client that rasterises SVG (a miss starts a check).
    "media.svgVerdict": (req: SvgVerdictRequest) => guard("media.svgVerdict", svgVerdicts.answer(req)),
    // The look's listing of a Lottie template, for a client that draws Lottie (a miss starts the look's check).
    "media.templateVerdict": (req: TemplateVerdictRequest) => guard("media.templateVerdict", templateVerdicts.answer(req)),
    // A pinned font file's capability URL.
    "fonts.url": (req: FontUrlRequest, options: object) => guard("fonts.url", fontsUrl(media?.fontUrls, principalOf(options), req)),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => previewHandlers({ guard: ctx.guard, media: ctx.mediaProxy, registry: ctx.registry, svgChecks: ctx.svgChecks, templateChecks: ctx.templateChecks, ownerOf: ctx.ownerOf, principalOf: ctx.principalOf });
