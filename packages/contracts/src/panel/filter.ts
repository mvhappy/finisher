// The partition request filter (first-class spec §5.8 item 1, the primary stop; plan 8K Task
// 16): what the desktop shell's per-instance partition calls from `webRequest.onBeforeRequest`.
// The TypeScript twin of `fin-plugin-api`'s `panel::filter::request_allowed`, held to the same
// golden cases (`PANEL_TABLES.filterCases`). One partition holds one instance, so the predicate
// takes the instance's package, never a frame: there is no frame-to-panel map to get wrong.
// Allowed: the instance's own package origin (a plain path, any resource type but `mainFrame`)
// and the host's frame document, only as the view's `mainFrame`. Everything else is cancelled.
// `data:` and `blob:` navigations make no request and never reach this predicate (cases marked
// `filterSees: false`): the navigation guard must refuse them.
import { PANEL_TABLES } from "../generated/panel-tables.ts";
import { type PanelPackage, panelHost, plainPath, splitUrl } from "./url.ts";

/** A request as the partition's `onBeforeRequest` sees it. */
export interface PanelRequest {
  readonly url: string;
  /** Electron's `resourceType` (`mainFrame`, `subFrame`, `script`, …). */
  readonly resourceType: string;
}

/** Whether a panel partition lets the request through; `instance` is the instance's package. */
export function requestAllowed(instance: PanelPackage, request: PanelRequest): boolean {
  const s = splitUrl(request.url);
  if (s === undefined || !plainPath(s.rest)) return false;
  if (`${s.scheme}://${s.authority}` === PANEL_TABLES.frameOrigin) return request.resourceType === "mainFrame";
  const host = panelHost(instance);
  return host !== undefined && s.scheme === PANEL_TABLES.panelScheme && s.authority === host && request.resourceType !== "mainFrame";
}
