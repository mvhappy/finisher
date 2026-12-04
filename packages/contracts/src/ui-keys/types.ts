// Public types for the pure menu and keybinding resolver with `whileInPanel`
// (first-class spec §4.2, §4.3, §4.5, §5.5, §5.16; plan 8K Task 11).
import type { Bind, CommandContribution, Keybinding, Keymap, MenuEntry } from "@finisher/core-types";
import type { CustomiseLayer } from "../generated/errors.ts";
import type { ExprHostContext, ExprJson } from "../ui-expr.ts";
import type { ShellAction, WhileInPanel } from "./actions.ts";

export type BindingTarget =
  | { readonly kind: "action"; readonly action: string }
  | { readonly kind: "command"; readonly command: string };

/**
 * Command metadata derived from the generated `CommandContribution` type: carries titles/icons,
 * UI audience filtering, and `writes` tracking without duplicating the schema by hand.
 */
export type CommandDescriptor = Readonly<
  Pick<CommandContribution, "name" | "title"> & Partial<Pick<CommandContribution, "icon" | "writes" | "audience">>
>;

/** One offered plugin or `@local/*` pack's UI key/menu/keymap contributions. */
export interface PluginUiKeyContribution {
  readonly pluginId: string;
  readonly layer: Extract<CustomiseLayer, "bundled" | "plugin" | "server" | "user">;
  readonly keybindings?: ReadonlyArray<Keybinding>;
  readonly keymaps?: ReadonlyArray<Keymap>;
  readonly menus?: ReadonlyArray<MenuEntry>;
  readonly commands?: ReadonlyArray<CommandDescriptor>;
}

/** Explicit keybinding overrides from a person/server/project layer. */
export interface LayerKeybindings {
  readonly layer: Exclude<CustomiseLayer, "kernel" | "bundled" | "plugin" | "managed">;
  readonly bindings: ReadonlyArray<Keybinding>;
}

/**
 * The winning value of 8I's class-V key `ui.keymap`, structurally matching `customise/resolve.ts`'s
 * `Resolved` entry (`resolved.values["ui.keymap"]`).
 */
export interface UiKeymapSelection {
  readonly value: unknown;
  readonly layer: CustomiseLayer;
  readonly profile?: string;
  readonly locked?: boolean;
}

/**
 * Resolves a short (unqualified) `ui.keymap` name to a qualified id (`@pub/pack:name`) or
 * `"default"` (the built-in keymap); `null`/`undefined` is a failed lookup, reported as
 * `keymapUnknown`, including for the spelling `default` when an alias of that name dangles.
 */
export type KeymapNameResolver = (shortName: string) => string | null | undefined;

export interface ResolveUiKeysInput {
  /** Shell action registry (defaults to `SEED_SHELL_ACTIONS`; sub-project 9 supplies its export). */
  readonly actions?: ReadonlyArray<ShellAction>;
  /** Kernel default keybindings (defaults to `defaultKernelKeybindings(actions)`). */
  readonly kernelKeybindings?: ReadonlyArray<Keybinding>;
  /** Optional kernel/host menu entries. */
  readonly kernelMenus?: ReadonlyArray<MenuEntry>;
  /** Offered plugins' UI key/keymap/menu contributions. */
  readonly plugins?: ReadonlyArray<PluginUiKeyContribution>;
  /** Winning `ui.keymap` selection from 8I's value resolver. */
  readonly keymapSelection?: UiKeymapSelection | undefined;
  /**
   * Optional short-name resolver for `ui.keymap` (wired to 8I's `resolveName(snapshot, "keymap", s)`
   * in `finisherd`). When omitted, short names fall back to fc §4.4 steps 2 & 5 over `plugins`.
   */
  readonly resolveKeymapName?: KeymapNameResolver;
  /** Explicit layer keybindings (`server`, `user`, `project`, `local`). */
  readonly layers?: ReadonlyArray<LayerKeybindings>;
}

export interface ResolvedKeybinding {
  readonly chord: string;
  readonly target: BindingTarget;
  readonly when?: ExprJson;
  readonly whenKey: string;
  readonly layer: CustomiseLayer;
  readonly source: string;
  readonly keymap?: string;
  readonly reserved: boolean;
  readonly whileInPanel: WhileInPanel;
  readonly writes: boolean;
}

export interface ResolvedMenuEntry {
  readonly where: string;
  readonly target: BindingTarget;
  /** Always the host action's title for shell actions, or the command's own title. */
  readonly title: string;
  readonly icon?: string;
  readonly when?: ExprJson;
  readonly group?: string;
  readonly order?: number;
  readonly args?: Readonly<Record<string, Bind>>;
  readonly layer: CustomiseLayer;
  readonly source: string;
}

export type KeyConflictReason =
  | "invalidChord"
  | "invalidTarget"
  | "commandUnknown"
  | "agentOnlyCommand"
  | "duplicateKeybinding"
  | "reservedChord"
  | "trustActionUnbindable"
  | "projectCannotBind"
  | "chordTaken"
  | "pluginConflict"
  | "keymapUnknown"
  | "keymapInvalidRef"
  | "keymapExtendsUnknown"
  | "keymapExtendsCycle"
  | "keymapExtendsDepth"
  | "invalidMenuWhere"
  | "foreignCommand"
  | "menuActionArgs";

export interface ConflictContender {
  readonly layer: CustomiseLayer;
  readonly source: string;
  readonly target: BindingTarget;
}

export interface UiKeyConflict {
  readonly reason: KeyConflictReason;
  readonly layer: CustomiseLayer;
  readonly source: string;
  readonly chord?: string;
  readonly whenKey?: string;
  readonly where?: string;
  readonly target?: BindingTarget;
  readonly winner?: ConflictContender;
  readonly contenders?: ReadonlyArray<ConflictContender>;
  readonly ref?: string;
  readonly message: string;
}

export interface UiKeyWarning {
  readonly reason: "actionUnknown";
  readonly layer: CustomiseLayer;
  readonly source: string;
  readonly action: string;
  readonly chord?: string;
  readonly where?: string;
  readonly message: string;
}

export type KeymapFallbackReason = "unset" | "invalidRef" | "unknownRef" | "projectNotAllowed" | "extendsInvalid";

export interface ResolvedKeymapInfo {
  readonly selected?: string;
  readonly requested?: string;
  readonly layer: CustomiseLayer;
  readonly fallback?: KeymapFallbackReason;
}

export interface ResolvedUiKeys {
  readonly keymap: ResolvedKeymapInfo;
  /** Bindings that can dispatch: which one does is decided per chord in the active context. */
  readonly keybindings: ReadonlyArray<ResolvedKeybinding>;
  /**
   * Plugin proposals left unbound by a `pluginConflict` (same chord and condition from two packs):
   * they never dispatch, but still contend in any context where they match, so a third proposal
   * matching there conflicts too instead of dispatching.
   */
  readonly contested: ReadonlyArray<ResolvedKeybinding>;
  readonly menus: ReadonlyArray<ResolvedMenuEntry>;
  readonly conflicts: ReadonlyArray<UiKeyConflict>;
  readonly warnings: ReadonlyArray<UiKeyWarning>;
}

export interface ContextBindingMatch {
  readonly binding?: ResolvedKeybinding;
  readonly conflict?: UiKeyConflict;
}

export type KeyFocusTarget = "host" | "panel";

export interface MatchKeyOptions {
  /** Where keyboard focus currently sits (`"host"` or `"panel"`). Default `"host"`. */
  readonly focus?: KeyFocusTarget;
  /** Host context for `when` expression evaluation. */
  readonly context?: ExprHostContext;
  /**
   * Dormant rule (fc §5.16): `true` when the chord was forwarded by a panel SDK in a client
   * without `before-input-event`. Only non-writing `host` actions are accepted.
   */
  readonly forwardedFromPanel?: boolean;
}

export type KeyDispatchResult =
  | {
      readonly to: "host";
      readonly binding?: ResolvedKeybinding;
      readonly reserved: boolean;
      readonly escapeFocus: boolean;
    }
  | {
      readonly to: "panel";
      readonly binding?: ResolvedKeybinding;
      readonly reserved: false;
      readonly escapeFocus: false;
      readonly conflict?: UiKeyConflict;
    }
  | {
      readonly to: "ignored";
      readonly reason: "invalidChord" | "forwardedNotAllowed" | "unbound" | "conflict";
      readonly binding?: ResolvedKeybinding;
      readonly conflict?: UiKeyConflict;
    };
