// Generated from the contracts' schemas and rules by packages/contracts/scripts/generate-page.mjs.
// Do not edit by hand: change the contract and run `pnpm regen`.

/** What the person's editor shows when they send a prompt (src/client-context.ts): ids only. */
export type ClientContext = {
  readonly timeline?: string;
  readonly selection?: ReadonlyArray<{
    readonly kind: "item" | "track" | "asset" | "marker" | "transition";
    readonly id: string;
  }>;
  readonly playhead?: string;
  readonly visible?: {
    readonly from: string;
    readonly to: string;
  };
  readonly branch?: string;
  readonly rev?: number;
};

/** The most entries a selection carries, and the longest id. */
export const CLIENT_SELECTION_MAX = 256;
export const CLIENT_ID_MAX = 128;
