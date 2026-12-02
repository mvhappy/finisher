// Panels' shared tables and predicates (first-class spec §5.8; plan 8K Task 16), for the desktop
// shell, `finisherd` and the harnesses: `@finisher/contracts/panel`.
export { PANEL_TABLES } from "../generated/panel-tables.ts";
export { type PanelRequest, requestAllowed } from "./filter.ts";
export { type HostFilter, HostOriginRefused, hostFilterFor, hostRequestAllowed, hostRequestAllowedBy } from "./host-filter.ts";
export { base32Lower, type PanelPackage, panelHost, panelOrigin, plainPath, pluginIdParts } from "./url.ts";
