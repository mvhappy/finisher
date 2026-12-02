// The value resolver's input and output (8I Task 5's contract; plugins-first-class §4.2, §4.3,
// §4.8). A `Snapshot` is everything the resolver reads, already loaded and parsed: the resolver is
// pure, and the layer readers (8I Task 7) and the project file's trust (Task 8) build it.
//
// This is the minimum of Task 5 that 8K Task 4's `ui.theme` and `ui.layout` consumer needs
// (`plugins/ui/appearance.ts`): the kernel keys over the value layers, the trusted project file
// with its `projectSettable` limit, and `managed` as a ceiling. Profiles and plugins' own
// `settings` keys come with 8I Tasks 2, 5 and 13, whose types (`CustomiseDoc`, `ProjectCustomise`,
// the packs) replace the layer shapes below.

import type { CustomiseLayer } from "@finisher/contracts/errors";
import type { KernelKey } from "@finisher/core-types";

export type { CustomiseLayer };

/** One layer's values (8I Decision 4's layer document, `values` only): kernel keys by name. */
export interface LayerDoc {
  readonly values?: Readonly<Record<string, unknown>>;
}

/** The project layer: the project file's values while trusted (`null` while untrusted or changed, Task 8). */
export interface SnapshotProject {
  readonly trusted: LayerDoc | null;
}

/** `managed` (agent §7.2): a ceiling, not a layer; a key it holds is locked to its value. */
export interface ManagedDoc {
  readonly values?: Readonly<Record<string, unknown>>;
}

/**
 * Everything the value resolver reads. `folder` is in the order (owner answer 3) but reserved:
 * nothing reads it.
 */
export interface Snapshot {
  /** The kernel key table (`KERNEL_KEYS` unless a test passes another). */
  readonly kernel: ReadonlyArray<KernelKey>;
  readonly server: LayerDoc;
  readonly user: LayerDoc;
  readonly folder?: LayerDoc;
  readonly project?: SnapshotProject;
  readonly local?: LayerDoc;
  readonly managed: ManagedDoc;
}

/** Who asks: a person sees everything; any other caller (agent, MCP, plugin) only agent-visible keys. */
export interface ResolveAsk {
  /** The project whose layer applies; without one the project layer is not read. */
  readonly projectId?: string;
  /** Only these keys (kernel keys or `defaults.provider.<capability>` keys); all when absent. */
  readonly keys?: ReadonlyArray<string>;
  readonly principal: { readonly human: boolean };
}

/** A value a stronger layer overrode. */
export interface Overridden {
  readonly layer: CustomiseLayer;
  readonly value: unknown;
}

/** A resolved value with its provenance (§4.8). For a non-human caller only `value` and `layer`. */
export interface Resolved {
  readonly value: unknown;
  readonly layer: CustomiseLayer;
  /** Set when `managed` fixes it. */
  readonly locked?: true;
  /** The values it overrides, strongest first. */
  readonly overrides?: ReadonlyArray<Overridden>;
}

/** Why an entry of a layer did not apply. */
export type IgnoredReason = "unknownKey" | "notProjectSettable";

export interface Ignored {
  readonly layer: CustomiseLayer;
  readonly key: string;
  readonly reason: IgnoredReason;
}

export interface ResolvedValues {
  readonly values: Readonly<Record<string, Resolved>>;
  readonly ignored: ReadonlyArray<Ignored>;
}
