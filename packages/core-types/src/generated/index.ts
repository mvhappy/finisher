/* eslint-disable */
/**
 * Generated from schema/fin-core.schema.json by scripts/generate.mjs.
 * Do not edit by hand: change the Rust types and run `pnpm --filter @finisher/core-types generate`.
 */

/**
 * How long a grant lives.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AclScope".
 */
export type AclScope = "static" | "owner";
/**
 * Whom an ACE names: a SID (a capability's, derived here) or a container by name (its SID
 * is Windows', [`super::appcontainer::sid`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AclTrustee".
 */
export type AclTrustee =
  | {
      kind: "sid";
      value: string;
    }
  | {
      kind: "container";
      value: string;
    };
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "IdRef".
 */
export type IdRef = string;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ActorKind".
 */
export type ActorKind = "user" | "agent" | "plugin" | "system" | "unknown";
/**
 * How the compositor chose its GPU adapter among those it enumerated (spec §5.2): the choice
 * is deterministic, so the same machine always draws on the same adapter.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AdapterPick".
 */
export type AdapterPick =
  "onlyOne" | "preferredType" | "tieBreak" | "software" | "forced" | "pinned" | "softwareFallback";
/**
 * Where the adapter's identity came from (6D): `none` when the worker chose by [`AdapterPick`]
 * alone, `env` when `FIN_GPU_ADAPTER` named it (set by `finisherd` from the first capability
 * answer, or by whoever started it), `probe` when the capability probe chose it as the best
 * of up to three enumerations (the identity `finisherd` then pins).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AdapterPinSource".
 */
export type AdapterPinSource = "none" | "env" | "probe";
/**
 * A GPU adapter's type (`wgpu::DeviceType`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AdapterType".
 */
export type AdapterType = "integrated" | "discrete" | "virtual" | "cpu" | "other";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AdvisoryAction".
 */
export type AdvisoryAction = "warn" | "disable";
/**
 * Who decided an approval.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DecidedBy".
 */
export type DecidedBy = "user" | "policy";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ApprovalDecision".
 */
export type ApprovalDecision = "allow" | "deny" | "expired";
/**
 * A name from a static table (fin-core events::names), or one a newer build wrote that this build's table lacks (kept when a stored entry is read; arch D51, D39).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StoredName".
 */
export type StoredName = string;
/**
 * A name from code or a static table (fin-core events::names); "other" for a value not in the table.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Name".
 */
export type Name = string;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Hashed".
 */
export type Hashed = string;
/**
 * Large or structured content (the agent kinds): inline JSON, or a [`BlobRef`] when
 * it would not fit an entry (Decision 20).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Body".
 */
export type Body =
  | {
      inline: unknown;
    }
  | {
      blob: BlobRef;
    };
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BlobHash".
 */
export type BlobHash = string;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DiffWithheldReason".
 */
export type DiffWithheldReason = "notPresent";
/**
 * The session mode a role's ceiling and a saved prompt's `mode` name, for a crate that reads
 * definitions and has no `fin-core` of its own (the SDK makes no `fin_core` type reachable).
 * A mirror of `fin-core`'s `AgentMode`: the same variants and wire form, kept equal by the
 * exhaustive [`From`] below (a new variant there does not compile here) and `session_mode_*`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionMode".
 */
export type SessionMode = "plan" | "draft" | "auto";
/**
 * How `fin` inside the sandbox reaches `finisherd` (spec §8.2–8.4).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FinEndpoint".
 */
export type FinEndpoint =
  | {
      kind: "tcp";
      port: number;
    }
  | {
      kind: "unixSocket";
      path: string;
    }
  | {
      kind: "pipe";
    };
/**
 * What runs the agent.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Harness".
 */
export type Harness = "builtin" | "claudeCode" | "codex" | "fake" | "plugin";
/**
 * The session's mode (§6.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentMode".
 */
export type AgentMode = "plan" | "draft" | "auto";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionPhase".
 */
export type SessionPhase = "started" | "resumed" | "interrupted" | "ended";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Code".
 */
export type Code = string;
/**
 * The kind of sign-in a CLI harness reports (CLI harnesses only).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SignIn".
 */
export type SignIn = "plan" | "key" | "unknown";
/**
 * How a tool result's txIds were joined to its call (§12.3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Attribution".
 */
export type Attribution = "exact" | "inferred" | "ambiguous" | "none";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Blake3Hex".
 */
export type Blake3Hex = string;
/**
 * How faithful a turn's content is (§12.6).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Capture".
 */
export type Capture = "exact" | "stream";
/**
 * Where a turn's cost comes from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CostBasis".
 */
export type CostBasis = "unknown" | "reported" | "priced" | "subscription";
/**
 * Why a model call was made, when it is not the conversation's next step (7B Decision 24).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TurnPurpose".
 */
export type TurnPurpose = "compaction";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StopReason".
 */
export type StopReason = "endTurn" | "toolUse" | "maxTokens" | "stopSequence" | "refusal" | "other";
/**
 * The kinds of named definitions an alias may point at (`names.<kind>.<short>`, §4.3). Each
 * carries the flags of its kind: aliases of kinds that steer an agent, cost money or authorise
 * (roles, prompts, skills, rubrics, QA profiles, keymaps, providers, profiles) are guarded and
 * never project-settable; the presentation kinds are project-settable.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AliasKind".
 */
export type AliasKind =
  | "captionStyle"
  | "formatTemplate"
  | "exportPreset"
  | "editPreset"
  | "theme"
  | "layout"
  | "role"
  | "prompt"
  | "skill"
  | "rubric"
  | "qaProfile"
  | "keymap"
  | "provider"
  | "profile";
/**
 * Horizontal alignment of each line inside the layout box.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Align".
 */
export type Align = "left" | "center" | "right";
/**
 * An analysis artifact: `ar:<kind>:<hex16>`, the hex being the first 16 lower-case hex digits of BLAKE3 over the recipe's canonical JSON.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArtifactRef".
 */
export type ArtifactRef = string;
/**
 * An artifact kind: a built-in's bare name (`BuiltinArtifactKind`) or a pack's `@<publisher>/<name>:<kind>`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArtifactKind".
 */
export type ArtifactKind = string;
/**
 * The runtime's provider class: part of the recipe, since GPU results differ (pl §8.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RuntimeProvider".
 */
export type RuntimeProvider = "cpu" | "gpu";
/**
 * `analysis.get`'s reply: a file in `in/`, or one page.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisGetReply".
 */
export type AnalysisGetReply =
  | {
      bytes: number;
      contentBlake3: string;
      /**
       * A plain name in this job's `in/` (`artifact-<n>.json`).
       */
      file: string;
    }
  | {
      /**
       * The whole artifact's size.
       */
      bytes: number;
      contentBlake3: string;
      /**
       * Base64 of this page's bytes.
       */
      data: string;
      page: number;
      pages: number;
    };
/**
 * A model as the journal names it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisModelRef".
 */
export type AnalysisModelRef =
  | {
      name: Name;
    }
  | {
      hashed: Hashed;
    };
/**
 * The execution provider of an analysis run.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisProvider".
 */
export type AnalysisProvider = "cpu" | "gpu";
/**
 * An analyzer as the journal names it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzerRef".
 */
export type AnalyzerRef =
  | {
      name: Name;
    }
  | {
      hashed: Hashed;
    };
/**
 * A job's terminal state.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobOutcome".
 */
export type JobOutcome = "succeeded" | "failed" | "cancelled" | "interrupted";
/**
 * The media an analyzer applies to.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaKind".
 */
export type MediaKind = "audio" | "video";
/**
 * What an analyzer reads.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzerInputs".
 */
export type AnalyzerInputs =
  | {
      channels: number;
      rate: number;
      type: "audio";
    }
  | {
      kinds: ArtifactKind[];
      type: "artifacts";
    };
/**
 * The safe-zone edge a caption block is placed against.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Anchor".
 */
export type Anchor = "top" | "middle" | "bottom";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnyPayload".
 */
export type AnyPayload =
  | SessionStart
  | SessionEnd
  | SessionUnclean
  | ConsentChanged
  | JournalDropped
  | LogCommit
  | CliCommand
  | RpcStats
  | EvalStats
  | FontsFetch
  | StorageState
  | PluginLifecycle
  | RegistryRefresh
  | PluginStats
  | PluginExit
  | PluginCommand
  | PluginFileEvent
  | PluginUiEvent
  | AnalysisRun
  | ModelFetch
  | ErrorInternal
  | ErrorPanic
  | JobDone
  | WorkerExit
  | LibraryScan
  | SandboxUnconfined
  | AuthPair
  | AgentSession
  | AgentTurn
  | AgentToolCall
  | AgentToolResult
  | AgentApproval
  | UiAction
  | ReviewVerdict
  | MediaCapabilitiesEvent
  | RenderStats
  | PreviewStats
  | RenderSample;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Version".
 */
export type Version = string;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Arch".
 */
export type Arch = "x86_64" | "aarch64" | "other";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "OsFamily".
 */
export type OsFamily = "linux" | "macos" | "windows" | "other";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BuildProfile".
 */
export type BuildProfile = "debug" | "release";
/**
 * What decided a purpose (Decision 8): the build default, the environment, or the user's
 * settings. Ordered weakest first; a stamp with two bases carries the weaker
 * ([`Basis::weaker`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Basis".
 */
export type Basis = "default" | "env" | "user";
/**
 * A purpose events are recorded for.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Purpose".
 */
export type Purpose = "diagnostics" | "training";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Purposes".
 */
export type Purposes = Purpose[];
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BranchId".
 */
export type BranchId = string;
/**
 * A primitive edit operation, tagged by `op`.
 *
 * `clip.insert`, `clip.trim` and `clip.delete` are client aliases of the `item.*` ops (plan 4C
 * Decision 6): [`crate::normalize`] rewrites them before a commit, so a stored transaction
 * never holds one, and internal and replay applies refuse them (`INVALID_OP`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Op".
 */
export type Op =
  | (AssetAdd & {
      op: "asset.add";
    })
  | (ItemInsert & {
      op: "item.insert";
    })
  | (ItemTrim & {
      op: "item.trim";
    })
  | (ItemDelete & {
      op: "item.delete";
    })
  | (ItemSlip & {
      op: "item.slip";
    })
  | (ItemSplit & {
      op: "item.split";
    })
  | (ItemMove & {
      op: "item.move";
    })
  | (ItemSlide & {
      op: "item.slide";
    })
  | (ItemLink & {
      op: "item.link";
    })
  | (ItemUnlink & {
      op: "item.unlink";
    })
  | (TransitionSet & {
      op: "transition.set";
    })
  | (TransitionRemove & {
      op: "transition.remove";
    })
  | (TrackAdd & {
      op: "track.add";
    })
  | (TrackRemove & {
      op: "track.remove";
    })
  | (TrackMove & {
      op: "track.move";
    })
  | (TrackSet & {
      op: "track.set";
    })
  | (TimelineAdd & {
      op: "timeline.add";
    })
  | (TimelineSet & {
      op: "timeline.set";
    })
  | (TimelineRemove & {
      op: "timeline.remove";
    })
  | (MarkerAdd & {
      op: "marker.add";
    })
  | (MarkerSet & {
      op: "marker.set";
    })
  | (MarkerRemove & {
      op: "marker.remove";
    })
  | (BinAdd & {
      op: "bin.add";
    })
  | (BinMove & {
      op: "bin.move";
    })
  | (BinRemove & {
      op: "bin.remove";
    })
  | (AssetMove & {
      op: "asset.move";
    })
  | (AssetReprobe & {
      op: "asset.reprobe";
    })
  | (AssetUpdate & {
      op: "asset.update";
    })
  | (AssetHash & {
      op: "asset.hash";
    })
  | (TrackRestore & {
      op: "track.restore";
    })
  | (TimelineRestore & {
      op: "timeline.restore";
    })
  | {
      id: string;
      op: "asset.remove";
    }
  | (ItemRemove & {
      op: "item.remove";
    })
  | (ItemRestore & {
      op: "item.restore";
    })
  | (ParamSet & {
      op: "param.set";
    })
  | (EffectAdd & {
      op: "effect.add";
    })
  | (EffectRemove & {
      op: "effect.remove";
    })
  | (EffectMove & {
      op: "effect.move";
    })
  | (KeyframeSet & {
      op: "keyframe.set";
    })
  | (KeyframeRemove & {
      op: "keyframe.remove";
    })
  | (KeyframeRestore & {
      op: "keyframe.restore";
    })
  | (EffectRestore & {
      op: "effect.restore";
    })
  | (StyleAdd & {
      op: "style.add";
    })
  | (StyleSet & {
      op: "style.set";
    })
  | (StyleRemove & {
      op: "style.remove";
    })
  | (StyleSetSafeArea & {
      op: "style.setSafeArea";
    })
  | (FontPinOp & {
      op: "font.pin";
    })
  | (FontUnpin & {
      op: "font.unpin";
    })
  | (FontRepin & {
      op: "font.repin";
    })
  | (CaptionSetText & {
      op: "caption.setText";
    })
  | (CaptionSetWords & {
      op: "caption.setWords";
    })
  | (CaptionSplit & {
      op: "caption.split";
    })
  | (CaptionMerge & {
      op: "caption.merge";
    })
  | (CaptionSetStyle & {
      op: "caption.setStyle";
    })
  | (MaskSet & {
      op: "mask.set";
    })
  | (MaskRemove & {
      op: "mask.remove";
    })
  | (TrackCloseRange & {
      op: "track.closeRange";
    })
  | (TrackOpenRange & {
      op: "track.openRange";
    })
  | (MaskAdd & {
      op: "mask.add";
    })
  | (MaskUpdate & {
      op: "mask.update";
    })
  | (MaskMove & {
      op: "mask.move";
    })
  | (MaskDrop & {
      op: "mask.drop";
    })
  | (ItemRelink & {
      op: "item.relink";
    })
  | (ProjectSetContentLanguage & {
      op: "project.setContentLanguage";
    })
  | {
      asset: string;
      at: Rational;
      duration: Rational;
      id: string;
      op: "clip.insert";
      sourceIn: Rational;
      track: string;
    }
  | {
      clip: string;
      delta: Rational;
      edge: Edge;
      op: "clip.trim";
    }
  | {
      clip: string;
      op: "clip.delete";
    };
/**
 * Exact rational seconds in canonical form: "n/d" in lowest terms with d > 1, or "n" when d is 1; no leading zeros, no "+", no "-0". The pattern checks the shape; lowest terms is checked by the parser.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Rational".
 */
export type Rational = string;
/**
 * A font file's container format.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFormat".
 */
export type FontFormat = "ttf" | "otf" | "ttc";
/**
 * The folder an asset's path is relative to, by kind. A library or linked-folder id is a
 * lower-case ULID, checked by shape only; the server maps it to a folder.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetRoot".
 */
export type AssetRoot =
  | {
      kind: "project";
    }
  | {
      id: string;
      kind: "library";
    }
  | {
      id: string;
      kind: "folder";
    }
  | {
      kind: "legacy";
    };
/**
 * Clockwise display rotation in degrees, from the track matrix.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Rotation".
 */
export type Rotation = 0 | 90 | 180 | 270;
/**
 * `item.insert`: an item of any kind (the flattened `body`, tagged by `kind`) at `at` on
 * `track`, `duration` long, with default common fields. `id` is a `$name` placeholder bound
 * to a new id of the item's kind.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemInsert".
 */
export type ItemInsert = {
  at: Rational;
  duration: Rational;
  id: string;
  mode: InsertMode;
  track: string;
} & ItemInsert1;
/**
 * How an insert makes room (plan 4C Decision 18): `ripple` moves every later item on the
 * track by the item's duration; `overwrite` takes the range over, removing the items inside it
 * and trimming the ones overlapping its ends (an item strictly containing it is
 * `OVERWRITE_SPLITS_ITEM`: split it first, `compose::overwrite`), and moves nothing else.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InsertMode".
 */
export type InsertMode = "ripple" | "overwrite";
export type ItemInsert1 =
  | {
      asset: string;
      kind: "clip";
      sourceIn: Rational;
      speed?: Rational;
    }
  | {
      kind: "caption";
      overrides?: {
        [k: string]: ParamValue;
      };
      source?: CaptionSource;
      style: string;
      words: Word[];
    }
  | {
      asset: string;
      kind: "graphic";
      slots?: {
        [k: string]: ParamValue;
      };
      sourceIn?: Rational;
    }
  | {
      asset: string;
      kind: "image";
    }
  | {
      kind: "adjustment";
    }
  | {
      kind: "nested";
      sourceIn: Rational;
      timeline: string;
    }
  | {
      generator: KindName;
      kind: "generator";
      params?: {
        [k: string]: ParamValue;
      };
      seed?: number;
      sourceIn?: Rational;
    };
/**
 * A parameter value: finite numbers round-trip bit for bit through stored JSON (serde_json's
 * `float_roundtrip`). Times, rationals, colours (`#rrggbb[aa]`) and enum values are text; an
 * asset reference is `{"asset": id}`, so every id a value carries is found without the
 * registry (plan 4C Decision 24).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ParamValue".
 */
export type ParamValue =
  | boolean
  | number
  | [number, number]
  | string
  | {
      asset: string;
    };
/**
 * A kind name: a built-in's bare name or a pack's `@<publisher>/<name>:<kind>`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KindName".
 */
export type KindName = string;
/**
 * Which edge of an item a trim moves.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Edge".
 */
export type Edge = "start" | "end";
/**
 * How a trim treats the rest of the track: `ripple` moves every later item by the change;
 * `roll` moves the cut between the item and the neighbour touching that edge (both change,
 * nothing else moves; `NOT_ADJACENT` without one); `overwrite` moves the edge itself, carving
 * whatever it extends over and leaving a gap when it shrinks; `strict` (internal: the inverse
 * of carving edits) moves the edge only, and an overlap it would make is `CLIP_OVERLAP` in
 * every apply mode.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrimMode".
 */
export type TrimMode = "ripple" | "roll" | "overwrite" | "strict";
/**
 * How a delete leaves its range: `ripple` closes the gap, `lift` leaves it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DeleteMode".
 */
export type DeleteMode = "ripple" | "lift";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Curve".
 */
export type Curve = "linear" | "equalPower";
/**
 * A transition's kind: a built-in (`crossfade`, `dissolve`) or a pack's `@<publisher>/<name>:<kind>`; any other bare name is a later release's built-in, kept.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TransitionKindName".
 */
export type TransitionKindName = string;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackKind".
 */
export type TrackKind = "video" | "audio" | "caption";
/**
 * What an asset is: `media` (video and/or audio; every pre-4C asset), `image`, `svg`,
 * `lottieTemplate` (a dotLottie template with replaceable slots), `font`, `lut` (a `.cube`
 * colour lookup table), or `matte` (schema 7: a greyscale video whose luma is a mask's alpha,
 * carrying `duration` and `video` like `media`; sub-project 6 spec §11.3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetKind".
 */
export type AssetKind = "media" | "image" | "svg" | "lottieTemplate" | "font" | "lut" | "matte";
/**
 * Where a pinned file comes from: a catalog entry's style (at the catalog version that
 * pinned it), or an imported font asset.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontSource".
 */
export type FontSource =
  | {
      catalog: string;
      entry: string;
      style: string;
      type: "catalog";
    }
  | {
      asset: string;
      type: "asset";
    };
/**
 * One item on a track. On the wire the body's `kind` and fields and the common fields sit
 * next to `id`, `start` and `duration` (both are flattened).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Item".
 */
export type Item = {
  audio?: AudioParams;
  blend?: BlendMode;
  crop?: Crop;
  duration: Rational;
  effects?: Effect[];
  /**
   * How the picture fills the frame (schema 7, plan 6D Decision 21); absent is `contain`.
   */
  fit?: Fit;
  /**
   * How a clip samples between its source frames (schema 7, plan 6D Decision 26); absent is
   * `none`. Only a clip's is set (the registry scopes the param to clips).
   */
  frameBlend?: FrameBlend;
  id: string;
  /**
   * Keyframes by registry path, each list sorted by `at`.
   */
  keyframes?: {
    [k: string]: Keyframe[];
  };
  /**
   * The link group (`lk<n>`) the item belongs to.
   */
  link?: string;
  mask?: Mask;
  /**
   * The mask list beside the legacy `mask` (schema 12, arch D47, #314): folded after it, in
   * order (`model::mask`).
   */
  masks?: MaskEntry[];
  opacity?: number;
  start: Rational;
  transform?: Transform;
} & Item1;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BlendMode".
 */
export type BlendMode = "normal" | "multiply" | "screen" | "overlay" | "add" | "darken" | "lighten";
/**
 * How a visual item's picture is sized into the frame before its transform (schema 7, plan 6D
 * Decision 21): `contain` fits it whole (the 4C behaviour), `cover` fills the frame (cropped
 * by it), `none` shows it at one source pixel per frame pixel; each centred.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Fit".
 */
export type Fit = "contain" | "cover" | "none";
/**
 * How a clip's source time is sampled (schema 7, plan 6D Decision 26): `none` draws the
 * nearest frame (the 4C behaviour), `blend` mixes the two frames around the source time by
 * its position between them.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FrameBlend".
 */
export type FrameBlend = "none" | "blend";
/**
 * How a keyframe's value moves to the next one.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Interp".
 */
export type Interp =
  | {
      type: "hold";
    }
  | {
      type: "linear";
    }
  | {
      type: "bezier";
      x1: number;
      x2: number;
      y1: number;
      y2: number;
    };
/**
 * How a mask combines with the masks before it (`m` the value so far, `c` its coverage):
 * `intersect` `m·c`, `subtract` `m·(1 − c)`, `add` `m + c − m·c`. The fold starts at 0 when
 * the first mask adds, else at 1.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskMode".
 */
export type MaskMode = "add" | "subtract" | "intersect";
/**
 * Where a mask's coverage comes from, tagged by `kind`: a `matte` asset, a `shape` or a
 * `track` matte. A reader keeps a source of any other kind as it is (it draws nothing).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskSource".
 */
export type MaskSource =
  | {
      kind: "matte";
      matte: string;
    }
  | (ShapeMask & {
      kind: "shape";
    })
  | {
      channel: MatteChannel;
      kind: "track";
      track: string;
    };
/**
 * A shape mask's outline.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ShapeKind".
 */
export type ShapeKind = "rect" | "ellipse";
/**
 * Which value of a track matte's composite masks: its alpha, or the Rec. 709 luma of its
 * premultiplied colour.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MatteChannel".
 */
export type MatteChannel = "alpha" | "luma";
export type Item1 =
  | {
      asset: string;
      kind: "clip";
      sourceIn: Rational;
      speed?: Rational;
    }
  | {
      kind: "caption";
      overrides?: {
        [k: string]: ParamValue;
      };
      source?: CaptionSource;
      style: string;
      words: Word[];
    }
  | {
      asset: string;
      kind: "graphic";
      slots?: {
        [k: string]: ParamValue;
      };
      sourceIn?: Rational;
    }
  | {
      asset: string;
      kind: "image";
    }
  | {
      kind: "adjustment";
    }
  | {
      kind: "nested";
      sourceIn: Rational;
      timeline: string;
    }
  | {
      generator: KindName;
      kind: "generator";
      params?: {
        [k: string]: ParamValue;
      };
      seed?: number;
      sourceIn?: Rational;
    };
/**
 * An edit intent (content `txIntent`): the transactions as committed (an edit's one tx, or a
 * history call's records, at most [`MAX_INTENT_TXS`]), or the request's normalised tx on
 * failure.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TxIntent".
 */
export type TxIntent = IntentTx[];
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "IntentOmitted".
 */
export type IntentOmitted = "tooLarge";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommitOutcome".
 */
export type CommitOutcome = "accepted" | "rebased" | "deduped" | "noOp" | "conflict" | "refused" | "dryRun";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommitRecord".
 */
export type CommitRecord =
  "edit" | "undo" | "redo" | "merge" | "pick" | "revert" | "checkpoint" | "branch" | "branchSet" | "recover" | "drop";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FetchOutcome".
 */
export type FetchOutcome = "ok" | "failed" | "cached";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StorageMode".
 */
export type StorageMode = "readOnly" | "writable";
/**
 * `content` or `code`; `unknown` when the call failed before a manifest was read.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginKindName".
 */
export type PluginKindName = "content" | "code" | "unknown";
/**
 * How a plugin or registry call ended.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginOutcome".
 */
export type PluginOutcome = "ok" | "refused" | "failed";
/**
 * A plugin as the journal names it: a bundled plugin by its table name, any other by the
 * journal's keyed hash of its id.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginRef".
 */
export type PluginRef =
  | {
      bundled: Name;
    }
  | {
      hashed: Hashed;
    };
/**
 * The overall risk shown to people (spec §4.3); `unknown` as for [`PluginKindName`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RiskName".
 */
export type RiskName = "low" | "medium" | "high" | "unknown";
/**
 * Where an installed plugin came from (spec §5.2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginSourceName".
 */
export type PluginSourceName = "bundled" | "registry" | "dev";
/**
 * Why a plugin process ended (spec §11).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginExitReason".
 */
export type PluginExitReason = "ok" | "crash" | "timeout" | "killed" | "oom" | "protocol" | "sandbox" | "idle";
/**
 * Why `args` is absent although training is on.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArgsOmitted".
 */
export type ArgsOmitted = "tooLarge";
/**
 * How a plugin command ended (spec §11; `failed`: the process crashed, broke the protocol or
 * the host failed, a deviation: the spec's list has no outcome for it).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginCommandOutcome".
 */
export type PluginCommandOutcome =
  ("conflict" | "timeout" | "failed") | "accepted" | "rebased" | "refused" | "invalid" | "data";
/**
 * Which direction a `plugin.file` run had (Decision 2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileDirection".
 */
export type PluginFileDirection = "import" | "export" | "publish";
/**
 * How a `plugin.file` run ended (Decision 8).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileOutcome".
 */
export type PluginFileOutcome =
  "ok" | "accepted" | "rebased" | "conflict" | "refused" | "invalid" | "timeout" | "failed";
/**
 * How a render ended.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiOutcome".
 */
export type PluginUiOutcome = "ok" | "invalid" | "timeout" | "failed";
/**
 * How a model fetch ended: downloaded, already placed, failed, or stopped by a person taking
 * its choice back (8C Task 29: `model.fetch` v2; not a failure, what arrived is kept).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelFetchOutcome".
 */
export type ModelFetchOutcome = "ok" | "failed" | "cached" | "cancelled";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SrcLoc".
 */
export type SrcLoc = string;
/**
 * Finisher-authored text with paths, the home, data and temp directories, the user name and the host name replaced by placeholders.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Scrubbed".
 */
export type Scrubbed = string;
/**
 * The thread that panicked (the plan's `thread: Name`, as a closed enum).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PanicThread".
 */
export type PanicThread = "main" | "worker" | "tick" | "writer" | "other";
/**
 * The process that panicked.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PanicWhere".
 */
export type PanicWhere = "finNode" | "finisherd" | "fin";
/**
 * How frames travel between the decoder, the compositor and the encoder (spec §5.4): through
 * host memory (`copy`; all of 6A) or as shared GPU surfaces (`zeroCopy`, 6G).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CopyPath".
 */
export type CopyPath = "copy" | "zeroCopy";
/**
 * A frame size as a bucket: the smallest standard size the frame fits within, by pixel count
 * (so a portrait clip buckets as its landscape twin): `sd` ≤ 960×540, `hd720` ≤ 1280×720,
 * `hd1080` ≤ 2048×1080, `qhd` ≤ 2560×1440, `uhd4k` ≤ 4096×2160, `uhd8k` above.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ResolutionBucket".
 */
export type ResolutionBucket = "sd" | "hd720" | "hd1080" | "qhd" | "uhd4k" | "uhd8k";
/**
 * A job's priority as submitted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobPriority".
 */
export type JobPriority = "interactive" | "normal" | "background";
/**
 * A helper's kind.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProcessHelperKind".
 */
export type ProcessHelperKind = "codec" | "plugin";
/**
 * Why a process ended. A closed list (`worker_exit_reasons_closed`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExitReason".
 */
export type ExitReason =
  | "done"
  | "idleExpired"
  | "recycled"
  | "cancelled"
  | "killed"
  | "crashed"
  | "hung"
  | "stalled"
  | "abandoned"
  | "spawnFailed"
  | "oom"
  | "protocolError";
/**
 * What the process was.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProcessRole".
 */
export type ProcessRole = "worker" | "helper";
/**
 * A library's effective storage kind.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryStorageName".
 */
export type LibraryStorageName = "local" | "network" | "sync";
/**
 * What started a scan: `add` (the first scan), `schedule` (the poll cadence or the full-scan
 * schedule), `demand` (someone asked, a freshness pass, a file found changed), `watch` (a local
 * root's watcher), `mount` (the root came back online).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ScanTrigger".
 */
export type ScanTrigger = "add" | "schedule" | "demand" | "watch" | "mount";
/**
 * The operating system a sandbox applies on.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxOs".
 */
export type SandboxOs = "linux" | "macos" | "windows";
/**
 * A sandbox profile (spec §8.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxProfileName".
 */
export type SandboxProfileName = "agent" | "hook" | "worker" | "plugin";
/**
 * Why a profile runs unconfined (F2: both run, with persistent warnings).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UnconfinedReason".
 */
export type UnconfinedReason = "landlockDisabled" | "profileNotReady";
/**
 * A pairing step.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PairOutcome".
 */
export type PairOutcome = "offered" | "redeemed" | "approved" | "rejected" | "expired" | "revoked";
/**
 * What a device runs on (`PLATFORMS`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PairPlatform".
 */
export type PairPlatform = "macos" | "windows" | "linux" | "ios" | "android" | "web" | "other";
/**
 * How a device reached the server (`ROUTE_KINDS`): a kind, never an address.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PairRoute".
 */
export type PairRoute = "loopback" | "lan" | "tailscale" | "public" | "connect" | "other";
/**
 * Who brought it about.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VerdictBy".
 */
export type VerdictBy = "user" | "agent" | "critic" | "policy";
/**
 * What the verdict is about (`none` for the outcome tracker's entries).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReviewItemKind".
 */
export type ReviewItemKind =
  "branchReview" | "mergeConflict" | "qaFinding" | "criticSummary" | "pluginSuggestion" | "none";
/**
 * What was decided or became of the work.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Verdict".
 */
export type Verdict =
  "accepted" | "rejected" | "merged" | "dismissed" | "changesRequested" | "undone" | "reverted" | "abandoned";
/**
 * How the outcome came about; absent for a person's decision on an item.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VerdictVia".
 */
export type VerdictVia = "undo" | "revert" | "archive" | "merge" | "critic" | "autoMerge";
/**
 * Who provides a backend (spec §6.1): the export-encoder policy and the capability report key
 * on it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BackendClass".
 */
export type BackendClass = ("os" | "gpu" | "software" | "plugin") | "other";
/**
 * Which way a backend serves a codec.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecDirection".
 */
export type CodecDirection = "decode" | "encode";
/**
 * How a codec direction is served: hardware, software, not at all, or not known yet (the
 * probe ran out of time, #1018: asked again).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SupportClass".
 */
export type SupportClass = "hw" | "sw" | "none" | "unknown";
/**
 * The sub-project 6 batch that closes a `laterBatch` gap.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GuidanceBatch".
 */
export type GuidanceBatch = "6B-2" | "6C" | "6D" | "6E" | "6F" | "6G";
/**
 * What a gap in the report is about (`fin-media`'s `GapCode`): the code only, never the
 * guidance text (the `fix` stays in the capability answer).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GapCode".
 */
export type GapCode =
  | "hevcExtensions"
  | "av1Extension"
  | "mediaFeaturePack"
  | "ltscStoreCodecs"
  | "gpuDriver"
  | "codecPlugin"
  | "laterBatch";
/**
 * The worker sandbox in force (spec §3.5): `none` in 6A.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Sandbox".
 */
export type Sandbox = "none" | "landlock" | "worker";
/**
 * A stage of a render, for [`RenderStats`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderPhase".
 */
export type RenderPhase = ("decode" | "composite" | "readback") | "encode" | "decodeAudio" | "mix" | "encodeAudio";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ChangeKind".
 */
export type ChangeKind = "added" | "removed" | "updated";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EntityKind".
 */
export type EntityKind =
  | "asset"
  | "track"
  | "timeline"
  | "item"
  | "transition"
  | "link"
  | "marker"
  | "bin"
  | "effect"
  | "style"
  | "font"
  | "project";
/**
 * How a caption's words animate (schema 7, plan 6D Decision 19): `none`, `pop` (the spoken
 * word bumps in scale), `karaoke` (spoken words take the highlight), `fade` (each word fades
 * in as it is spoken) or `slideUp` (the block rises in). A style stores `none` as absent.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionAnimation".
 */
export type CaptionAnimation = "none" | "pop" | "karaoke" | "fade" | "slideUp";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ApprovalKind".
 */
export type ApprovalKind = "rule" | "budget" | "provider" | "plugin";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArchiveFormat".
 */
export type ArchiveFormat = "zip";
/**
 * How a mapped file may be used.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileMode".
 */
export type FileMode = "read" | "write" | "readWrite";
/**
 * Who provides a backend (spec §6.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VendorClass".
 */
export type VendorClass = "os" | "gpu" | "software" | "plugin";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioCodec".
 */
export type AudioCodec = ("aac" | "opus" | "mp3" | "flac" | "alac" | "pcm" | "ac3" | "eac3") | "vorbis" | "other";
/**
 * An audio codec profile a capability row is about, beyond the codec's base one (a row without
 * one is the codec as a whole: for AAC, AAC-LC).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioProfile".
 */
export type AudioProfile = "heAac";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Direction".
 */
export type Direction = "decode" | "encode";
/**
 * How a codec direction is served (v2): in hardware, in software, not at all, or not known
 * yet.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CapLevel".
 */
export type CapLevel = ("hw" | "sw" | "none") | "unknown";
/**
 * The sub-project 6 batch that closes a `laterBatch` gap. (6B-2 closed its gaps: Linux VP9 is
 * libvpx, H.264 and HEVC take the codec plugin; the journal's `GuidanceBatch` keeps `6B-2`
 * for entries already written.)
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Batch".
 */
export type Batch = "6C" | "6D" | "6E" | "6F" | "6G";
/**
 * What a gap in the report is about: one closed table (`fin-codecs`' `probe/guidance.rs`
 * holds the text).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GuidanceCode".
 */
export type GuidanceCode =
  | "hevcExtensions"
  | "av1Extension"
  | "mediaFeaturePack"
  | "ltscStoreCodecs"
  | "gpuDriver"
  | "codecPlugin"
  | "laterBatch";
/**
 * A resolved value (plan 4C Decision 12): colours are sRGB `[r, g, b, a]` in 0…1.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanValue".
 */
export type PlanValue =
  | boolean
  | number
  | [number, number]
  | [number, number, number, number]
  | string
  | {
      asset: string;
    };
/**
 * Which fade a [`Shape`] is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioShapeKind".
 */
export type AudioShapeKind = "fadeIn" | "fadeOut" | "crossIn" | "crossOut";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VideoCodec".
 */
export type VideoCodec = ("av1" | "h264" | "hevc" | "vp9" | "vp8" | "proRes") | "other";
/**
 * What a badge marks.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BadgeTarget".
 */
export type BadgeTarget = "item" | "asset" | "track" | "rail";
/**
 * A `when` expression (first-class spec §5.4): a literal, `{path}`, a comparison `{eq|ne|lt|le|gt|ge: [a, b]}`, `{and|or: [...]}` or `{not: e}`; at most 32 nodes and depth 8.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiExpr".
 */
export type UiExpr = unknown;
/**
 * A value assigned to a theme token.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TokenValue".
 */
export type TokenValue = boolean | number | string;
/**
 * Where a bound value comes from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Bind".
 */
export type Bind =
  | {
      state: string;
    }
  | {
      context: string;
    }
  | {
      live: string;
    }
  | {
      item: string;
    };
/**
 * Where one input is, here.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Bound".
 */
export type Bound =
  | (BoundFile & {
      type: "present";
    })
  | {
      dir: string;
      type: "presentDir";
    }
  | {
      /**
       * `fin-library`'s `Expect`: `{size, mtimeNs, fileId?, dev?}`.
       */
      expect: unknown;
      /**
       * The library hydrates cloud-only files when read.
       */
      hydrate?: boolean;
      root: string;
      type: "libraryFile";
    }
  | {
      reason?: string;
      type: "absent";
    };
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BranchState".
 */
export type BranchState = "active" | "archived" | "merged";
/**
 * A record's kind and what it points at (spec §4.2). Serialised (in `CommittedTx.link`) as
 * `{"kind": "<kind>", …fields}`, camelCase, absent optional fields omitted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Link".
 */
export type Link =
  | {
      kind: "edit";
    }
  | {
      kind: "undo";
      undoes: string[];
    }
  | {
      kind: "redo";
      redoes: string;
    }
  | {
      from: string;
      kind: "merge";
      mergeId: string;
      origin: string;
      sourceAt?: LogPos;
    }
  | {
      from: string;
      kind: "cherryPick";
      origin: string;
      originHash?: string;
      recovers?: string;
    }
  | {
      kind: "revert";
      reverts: string;
    }
  | {
      kind: "checkpoint";
      name: string;
      recovers?: string;
    }
  | {
      appender?: string;
      branchId: string;
      epoch: number;
      forkHash?: string;
      forkSeq: number;
      kind: "branch";
      name: string;
      parent?: string;
      recovers?: string;
    }
  | {
      appender?: string;
      archived?: boolean;
      at?: LogPos;
      branchId: string;
      from?: string;
      kind: "branchSet";
      name?: string;
      recovers?: string;
    }
  | {
      drops?: string[];
      from: string;
      kind: "drop";
      recovers?: string;
      undrops?: string[];
    }
  | {
      from: string;
      kind: "present";
      mergeId: string;
      present: string[];
      sourceAt?: LogPos;
    };
/**
 * Why the project is read-only (spec §3.7). Import sets `ChainFork`, `ConflictCopy`,
 * `NewerFormat` and `ImportError`; the project file sets `NewerFormat` and `OldLayout`
 * (spec §4.9.5: a folder below this code's format, never converted); the lease sets
 * `LeaseHeld`, `LeaseLost` and `CatchingUp` (`Store::read_only` combines them).
 *
 * Not in the spec's table (Task 20 adds them):
 * - `ImportError`: a record on the resolved chain cannot be applied
 *   ([`ImportReport::error`]). Writing past it would build a line that servers able to
 *   replay it see as a fork, so commits and export wait until a later pass no longer
 *   reports it.
 * - `CatchingUp`: the lease was just acquired, and no import pass at the new epoch has yet
 *   resolved every branch with nothing waiting (after waiting out the directory-cache
 *   window when another server wrote before). Until then a commit or an export could extend
 *   a line the folder has already moved past (plan Task 11, ordering rule).
 * - `Disconnected`: the database was not reopened after a rebuild's swap (#762,
 *   `Store::reconnect`): nothing is read or written until the project is opened again.
 *
 * Precedence, highest first: `Disconnected` (there is no database to read the rest from),
 * `ChainFork`, `ConflictCopy`, `NewerFormat`, `OldLayout`, `ImportError` (the folder's
 * content: a person or an update must act, whoever holds the lease; neither `NewerFormat`
 * nor `OldLayout` ever takes the lease), then
 * `LeaseLost`, `LeaseHeld`, `CatchingUp` (the lease: resolved by waiting or a takeover).
 *
 * Scopes (U2 stage 2, spec 4 §4.9.3): `ChainFork`, and `ConflictCopy` of a branch's own
 * file, make only that branch's subtree read-only (`BranchStatus::read_only`); any other
 * conflict copy, `Disconnected`, `NewerFormat`, `OldLayout` and `ImportError` are the
 * project's (`Store::read_only`). `RemoteOwner` and the lease's reasons (`LeaseHeld`,
 * `LeaseLost`, `CatchingUp`; U2 stage 3 Task 8) are a branch's own. A write's reason is the
 * project's, else its subtree's, else `RemoteOwner`, else its lease's
 * (`Store::read_only_for`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReadOnlyReason".
 */
export type ReadOnlyReason =
  | (
      | "LEASE_HELD"
      | "LEASE_LOST"
      | "CHAIN_FORK"
      | "CONFLICT_COPY"
      | "NEWER_FORMAT"
      | "OLD_LAYOUT"
      | "IMPORT_ERROR"
      | "CATCHING_UP"
      | "DISCONNECTED"
    )
  | "REMOTE_OWNER";
/**
 * A built-in artifact kind. `transcript` is made in 8C; the others are reserved by name for
 * 8D–8F (they parse, and the host refuses them `ANALYZER_NOT_FOUND` until their batch).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BuiltinArtifactKind".
 */
export type BuiltinArtifactKind =
  "transcript" | "scenes" | "loudness" | "audioClasses" | "beats" | "tracks" | "cropPath";
/**
 * A media-cache entry's recipe family.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CacheEntry".
 */
export type CacheEntry = "proxy" | "pcm48";
/**
 * Why a `cancel` was sent.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CancelReason".
 */
export type CancelReason = "cancel" | "pause";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UnmeasuredReason".
 */
export type UnmeasuredReason = "fontMissing" | "fontFetchFailed" | "fontUnpinned" | "noMeasurer";
/**
 * How a neighbour changed since the op was written.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NeighbourChange".
 */
export type NeighbourChange = "moved" | "removed";
/**
 * Chroma subsampling.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Chroma".
 */
export type Chroma = "mono" | "yuv420" | "yuv422" | "yuv444";
/**
 * Where 4:2:0 chroma samples sit relative to luma.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ChromaSiting".
 */
export type ChromaSiting = "unknown" | "left" | "center" | "topLeft";
/**
 * How a clip overlay draws its marks on the clip body (fc §5.13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ClipAs".
 */
export type ClipAs = "strip" | "heat" | "ticks" | "keys" | "label";
/**
 * Chroma subsampling, as the capability report names it (`fin-media` `Chroma`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecChroma".
 */
export type CodecChroma = "mono" | "yuv420" | "yuv422" | "yuv444";
/**
 * How far a seek may have to decode, which the `codec` conformance profile holds the backend
 * to (media §13.5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SeekCost".
 */
export type SeekCost = "frame" | "keyframe" | "stream";
/**
 * A codec profile a capability row is about (absent: the codec as a whole).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Profile".
 */
export type Profile =
  | "baseline"
  | "main"
  | "high"
  | "main10"
  | "profile0"
  | "profile2"
  | "high10"
  | "high422"
  | "main422_10"
  | "proRes422"
  | "proRes4444"
  | "other";
/**
 * The container family, from `ftyp`'s brands or the EBML `DocType`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ContainerKind".
 */
export type ContainerKind = "mp4" | "mov" | "webm" | "matroska";
/**
 * A project's collection policy (Decision 13): `finisher.project.json` `collect`, read by
 * `fin-store` and fed to the journal. `never` binds every collaborator's server: no entry of
 * the project is recorded, and setting it purges the project's entries. A project whose
 * policy is not known (not open here) is neither: the journal drops its new entries and
 * purges nothing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CollectPolicy".
 */
export type CollectPolicy = "never" | "default";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Matrix".
 */
export type Matrix = ("bt709" | "bt601" | "unknown") | "bt2020Ncl" | "identity";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Primaries".
 */
export type Primaries = ("bt709" | "bt2020" | "unknown") | "bt601_625" | "bt601_525" | "displayP3";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Range".
 */
export type Range = "full" | "limited";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Transfer".
 */
export type Transfer = ("srgb" | "linear" | "unknown") | "bt709" | "pq" | "hlg";
/**
 * Whether a command's old name still runs (arch D54 for `plugin:` names, #550), as `fin`'s
 * own registry aliases: `live` stands for the command, `retired` names it for rules that only
 * tighten and lifts nothing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandAliasState".
 */
export type CommandAliasState = "live" | "retired";
/**
 * Where a command is listed (fc §5.15): listing only, never authority.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandAudience".
 */
export type CommandAudience = "agent" | "ui";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandClientSelectedKind".
 */
export type CommandClientSelectedKind = "item" | "track" | "asset" | "marker" | "transition";
/**
 * What selection context a client may bind into a command's arguments by name (fc §3.8).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandInput".
 */
export type CommandInput = "none" | "selection";
/**
 * The typed id kind a workflow step output may carry (fc §3.9, plan 8L Decision 10): only
 * server-resolved ids flow between steps, never free text or arbitrary plugin data.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "OutputIdKind".
 */
export type OutputIdKind = "branch" | "item" | "asset" | "job";
/**
 * What a command returns, at most one envelope line (1 MiB). `tx` is committed by the host
 * under the invoker with `baseRev = rev` and `via` set by the host only; plugins propose,
 * fin-core decides (spec §2.5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandOut".
 */
export type CommandOut =
  | {
      kind: "tx";
      /**
       * The oldest model schema that reads these ops (#720, owner ruling option 1),
       * `fin_core::upgrade::floor_for` of `schema_version`: a host one step behind the plugin
       * that meets it reads the ops strictly and commits them at its own version. The SDKs
       * set it only for a host announcing [`crate::features::TX_FLOOR`] (one built before it
       * refuses the key); absent: `schema_version` itself.
       */
      minSchemaVersion?: number;
      ops: Op[];
      /**
       * The model schema the ops are written in: the plugin's own fin-core (or core-types),
       * which the SDKs stamp (audit PLUG-1). The host accepts its own schema and an older
       * one whose steps up are identities for client ops, as for a client's transaction;
       * any other is `SCHEMA_VERSION`. Absent: the host's own.
       */
      schemaVersion?: number;
    }
  | {
      kind: "data";
      value: unknown;
    };
/**
 * What became of a command run.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandOutcome".
 */
export type CommandOutcome = "accepted" | "rebased" | "conflict" | "data";
/**
 * One purpose's switch.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Switch".
 */
export type Switch = "on" | "off";
/**
 * Training's state: `undecided` until a person answers (the onboarding question). It
 * records no content, exactly like `off`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrainingState".
 */
export type TrainingState = "on" | "off" | "undecided";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Container".
 */
export type Container = "mp4";
/**
 * Which way the file goes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileDirection".
 */
export type FileDirection = "import" | "export" | "publish";
/**
 * An event a hook can subscribe to (arch §10 without `PreOp`/`PostOp`, spec §9.1).
 * `PreRender` and `PostRender` are accepted and inert until a render job kind exists.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookEvent".
 */
export type HookEvent =
  | "SessionStart"
  | "SessionEnd"
  | "UserPrompt"
  | "PreCommand"
  | "PostCommand"
  | "BranchReady"
  | "PreMerge"
  | "PostMerge"
  | "PreRender"
  | "PostRender"
  | "JobDone"
  | "Approval"
  | "Notification";
/**
 * What a hook's timeout or other failure answers (Decision 3; `HookSpec.onTimeout` in
 * `@finisher/contracts` for a command hook, `HookContribution.onTimeout` for a
 * plugin handler).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookOnTimeout".
 */
export type HookOnTimeout = "allow" | "block";
/**
 * What a slot's value hangs on.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SlotOn".
 */
export type SlotOn = "project" | "timeline" | "track" | "item" | "asset";
/**
 * The closed set of shell dock zones (fc §5.7, §5.16; preview).
 * Never includes a layer over the preview canvas (fc §5.8).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DockZone".
 */
export type DockZone = "left" | "right" | "bottom" | "top" | "floating" | "window:secondary";
/**
 * Where a handle, tool or overlay is drawn.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "On".
 */
export type On = "preview" | "timeline";
/**
 * A handle's shape.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HandleShape".
 */
export type HandleShape = "point" | "box" | "path" | "angle" | "range";
/**
 * A `field`'s input, by kind. Every variant is a struct, `Bool {}` included: serde ignores the
 * extra keys of an internally tagged unit variant, which `deny_unknown_fields` refuses only on
 * a struct variant.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FieldInput".
 */
export type FieldInput =
  | {
      kind: "bool";
    }
  | {
      kind: "int";
      max?: number;
      min?: number;
    }
  | {
      kind: "number";
      max?: number;
      min?: number;
    }
  | {
      kind: "string";
      maxLength?: number;
    }
  | {
      kind: "enum";
      values: string[];
    };
/**
 * A mark's shape, for timeline and preview overlays and a tool's draft (fc §5.13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MarkShape".
 */
export type MarkShape = ("marker" | "range" | "heat" | "box" | "path" | "polyline" | "polygon") | "label" | "thumb";
/**
 * What a rail item opens.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RailTarget".
 */
export type RailTarget =
  | {
      pane: string;
    }
  | {
      panel: string;
    }
  | {
      browser: RailBrowser;
    };
/**
 * The host browsers a rail item may open on the plugin's content.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RailBrowser".
 */
export type RailBrowser = "styles" | "templates" | "effects" | "presets";
/**
 * One element of a declarative tree.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Element".
 */
export type Element =
  | {
      children: Element[];
      title?: Text;
      type: "section";
      when?: UiExpr;
    }
  | {
      children: Element[];
      type: "row";
      when?: UiExpr;
    }
  | {
      text: Text;
      type: "text";
      when?: UiExpr;
    }
  | {
      empty?: Element;
      item: Element;
      items: Bind;
      type: "list";
      when?: UiExpr;
    }
  | {
      bind: FieldTarget;
      input: FieldInput;
      label: string;
      type: "field";
      when?: UiExpr;
    }
  | {
      command?: CommandCall;
      icon?: string;
      label: string;
      type: "button";
      /**
       * A fixed URL under one of the plugin's `net` origins, opened in the system browser.
       */
      url?: string;
      when?: UiExpr;
    }
  | {
      label?: string;
      type: "progress";
      value: Bind;
      when?: UiExpr;
    }
  | {
      ref: ThumbRef;
      type: "thumb";
      when?: UiExpr;
    }
  | {
      text?: Text;
      type: "empty";
    }
  | {
      label?: string;
      type: "meter";
      value: Bind;
      when?: UiExpr;
    }
  | {
      accept: DropAccept[];
      command: CommandCall;
      label: string;
      type: "drop";
      when?: UiExpr;
    };
/**
 * What a `field` edits.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FieldTarget".
 */
export type FieldTarget =
  | {
      param: string;
    }
  | {
      slot: string;
    }
  | {
      setting: string;
    }
  | {
      arg: ArgTarget;
    };
/**
 * A thumbnail's reference: a bound value, or a literal asset id or artifact reference.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbRef".
 */
export type ThumbRef = Bind | string;
/**
 * What a `drop` accepts: ids of these, never files or paths.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DropAccept".
 */
export type DropAccept = "asset" | "item" | "track" | "mark";
/**
 * A toast's level.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ToastLevel".
 */
export type ToastLevel = "info" | "success" | "warning" | "error";
/**
 * Base palette a theme inherits omitted tokens from (fc §5.6).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThemeBase".
 */
export type ThemeBase = "light" | "dark";
/**
 * A tool's gesture: what the host turns the pointer into.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Gesture".
 */
export type Gesture = "point" | "drag" | "rect" | "path" | "range" | "pick";
/**
 * A gesture's modifiers, by meaning: the client maps each to its own keys and buttons, so no
 * key or button name is accepted (fc §5.12, U9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GestureOption".
 */
export type GestureOption = "constrain" | "alternate" | "fine";
/**
 * What a `pick` gesture picks.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PickTarget".
 */
export type PickTarget = "item" | "asset" | "track" | "mark";
/**
 * Every key of spec §4.2, consumed or not. The UI kinds sit under `contributes.ui`, one key
 * per surface (first-class spec §3.13, §5.3), and are named `ui.<surface>`; two are sub-kinds
 * inside their parent's key (8K Decision 1): `ui.overlays.clip` is `contributes.ui.overlays.clip`
 * and `ui.surfaces.cards` is `contributes.ui.surfaces.cards`. `fileCommands` replaced the cut
 * `importers` (§3.11; audit PLUG-6).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ContributionKind".
 */
export type ContributionKind =
  | (
      | "fontCatalogs"
      | "captionStyles"
      | "commands"
      | "hooks"
      | "skills"
      | "prompts"
      | "roles"
      | "rubrics"
      | "analyzers"
      | "providers"
      | "codecBackends"
      | "matteProducers"
      | "audioProcessors"
      | "luts"
      | "effects"
      | "transitions"
      | "lottieTemplates"
      | "formatTemplates"
      | "exportPresets"
      | "qaProfiles"
      | "duckingRules"
      | "editPresets"
      | "ui.surfaces"
      | "ui.inspectors"
      | "ui.overlays"
      | "ui.railItems"
      | "ui.menus"
      | "ui.keybindings"
      | "ui.keymaps"
      | "ui.themes"
      | "ui.layouts"
      | "ui.panels"
      | "ui.handles"
      | "ui.tools"
      | "ui.overlays.clip"
      | "ui.editors"
      | "ui.surfaces.cards"
      | "agentProviders"
      | "slots"
      | "fileCommands"
      | "embedders"
    )
  | "generators"
  | "settings"
  | "profiles"
  | "suggestions"
  | "workflows";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectId".
 */
export type ProjectId = string;
/**
 * The three kinds of precedence (§4.3). A kernel key is a value; named definitions and
 * authority are not keys, but the class is part of every customisable thing's schema.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PrecedenceClass".
 */
export type PrecedenceClass = "V" | "N" | "A";
/**
 * A key's default in the `kernel` layer.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyDefault".
 */
export type KeyDefault = null | string | string[];
/**
 * A parameter of a key name: the row stands for one key per value of it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyParam".
 */
export type KeyParam = "capability";
/**
 * What a key's value is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyValueType".
 */
export type KeyValueType =
  | {
      of: AliasKind;
      shape: "ref";
    }
  | {
      of: AliasKind;
      shape: "refList";
    }
  | {
      shape: "provider";
    }
  | {
      maxBytes: number;
      maxDepth: number;
      of: InlineKind;
      shape: "inline";
    };
/**
 * What an inline value is. The server checks this much and reads nothing else into it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InlineKind".
 */
export type InlineKind = "document" | "languageTag";
/**
 * A generation modality (sub-project 8 spec §9.1's `providers[].modalities`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Modality".
 */
export type Modality = "image" | "video" | "voice" | "music" | "sfx" | "dubbing";
/**
 * A spec's default, as its value would be written (`null`: none, the value is per entity or
 * the parameter is optional).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DefaultValue".
 */
export type DefaultValue = null | boolean | number | [number, number] | string;
/**
 * How `analysis.get` delivers an artifact.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Delivery".
 */
export type Delivery = "file" | "inline";
/**
 * `EXPORT_DESTINATION`'s reasons other than `space`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DestinationProblem".
 */
export type DestinationProblem = "exists" | "protected" | "notWritable" | "name";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DeviceAccess".
 */
export type DeviceAccess = "read" | "readWrite";
/**
 * A project's policy as `fin diagnostics show` reports it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectPolicy".
 */
export type ProjectPolicy = "default" | "never" | "unknown";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JournalState".
 */
export type JournalState = "off" | "on" | "suspended";
/**
 * Why the probe left a hardware encoder out (plan 6B-1 Decision 19).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExclusionReason".
 */
export type ExclusionReason = "openFailed" | "failed" | "hung";
/**
 * A parameter's default as a manifest writes it. A mirror of `fin-core`'s `ParamValue`: the
 * same variants and wire form, kept equal by the exhaustive crate-private conversions below (a
 * new variant on either side does not compile) and `pack_param_value_*`. They are methods, not
 * `From` impls: a trait impl is public and would name `fin_core` in the API.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PackParamValue".
 */
export type PackParamValue =
  | boolean
  | number
  | [number, number]
  | string
  | {
      asset: string;
    };
/**
 * A bound: a number's, or a `vec2`'s per component.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PackParamBound".
 */
export type PackParamBound = number | [number, number];
/**
 * The size a pass writes, relative to the stage's input (an effect), the frame (a transition
 * or generator): `same`, or `{"level": k}`, `k` box levels below it. A pass is never finer
 * than any picture it reads (stage validation, `stagePasses`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PassSize".
 */
export type PassSize =
  | "same"
  | {
      level: number;
    };
/**
 * What an effect kind processes: pictures (on items of video tracks) or sound (on clips of
 * audio tracks).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectDomain".
 */
export type EffectDomain = "visual" | "audio";
/**
 * Why a check failed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "QualifyFailure".
 */
export type QualifyFailure = "psnr" | "ssim" | "frameCount" | "frameId" | "keyframes" | "size" | "encode" | "decode";
/**
 * `auto`: a hardware encoder that passed this machine's quality check, else software;
 * `software`: software encoders only, for when the same encoder on every machine matters more
 * than speed. A class of capability, never a backend (Decision 2); output is still not
 * byte-identical across machines (Decision 14). A pack template that sets it needs host API 1.6.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EncoderChoice".
 */
export type EncoderChoice = "auto" | "software";
/**
 * One engine event (`Engine.onEvent`), tagged by `type`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EngineEvent".
 */
export type EngineEvent =
  | {
      tx: CommittedTx;
      type: "applied";
    }
  | {
      status: ProjectStatusView;
      type: "status";
    }
  | {
      branch: string;
      fromRev: number;
      generation: number;
      incarnation: string;
      own: boolean;
      quarantined: number;
      type: "rewound";
    }
  | {
      incarnation: string;
      type: "rebuilt";
    }
  | {
      error: CoreError;
      fatal: boolean;
      type: "error";
    }
  | {
      dropped: number;
      type: "lagged";
    }
  | {
      collect: CollectPolicy;
      type: "collect";
    }
  | {
      branches: string[];
      type: "readOnlyChanged";
    };
/**
 * The lease as one server sees it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LeaseState".
 */
export type LeaseState =
  | {
      epoch: number;
      state: "held";
    }
  | {
      ageServerMs?: number | null;
      epoch: number;
      holder: string;
      state: "heldElsewhere";
    }
  | {
      epoch: number;
      holder: string;
      state: "stale";
    }
  | {
      reason: string;
      state: "lost";
    };
/**
 * The project folder's storage kind: `local`, `network` or `sync:<provider>`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StorageKind".
 */
export type StorageKind =
  | "local"
  | "network"
  | "sync:dropbox"
  | "sync:syncthing"
  | "sync:icloud"
  | "sync:onedrive"
  | "sync:googledrive"
  | "sync:unknown";
/**
 * How an HDR source was brought to SDR (Decision 9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ToneMapped".
 */
export type ToneMapped = "os" | "shader";
/**
 * What a merge does with a source record (the review's `status`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EntryStatus".
 */
export type EntryStatus = "willMerge" | "alreadyPresent" | "dropped" | "excluded" | "dependsOnSkipped" | "conflict";
/**
 * The type of a directory entry as listed (never by following a link). Windows reparse
 * points with a name-surrogate tag (symlinks, junctions, mount points) are `symlink` in a
 * [`ScanEntry`] (see [`crate::listing`]); anything that is neither a regular file, a
 * directory nor a link (sockets, devices, FIFOs) is `other`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EntryType".
 */
export type EntryType = "file" | "dir" | "symlink" | "other";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Ulid".
 */
export type Ulid = string;
/**
 * Which program emitted an entry. The server sets it from the connection's principal (5A
 * Decision 27: `local` and `agent` → `fin`, `mcp` → `mcp`, `console` → `console`, `device` →
 * `ui`), never from the payload. `console`, a person at the server, sends no events of its
 * own; `mcp`, the MCP adapter (D16), sends the kinds `fin` does.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Source".
 */
export type Source = "fin" | "finisherd" | "finNode" | "ui" | "agent" | "console" | "mcp";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EventPayload".
 */
export type EventPayload =
  | {
      kind: "session.start";
      kv: 1;
      payload: SessionStart;
    }
  | {
      kind: "session.end";
      kv: 1;
      payload: SessionEnd;
    }
  | {
      kind: "session.unclean";
      kv: 1;
      payload: SessionUnclean;
    }
  | {
      kind: "consent.changed";
      kv: 1;
      payload: ConsentChanged;
    }
  | {
      kind: "journal.dropped";
      kv: 1;
      payload: JournalDropped;
    }
  | {
      kind: "log.commit";
      kv: 3;
      payload: LogCommit;
    }
  | {
      kind: "cli.command";
      kv: 1;
      payload: CliCommand;
    }
  | {
      kind: "rpc.stats";
      kv: 1;
      payload: RpcStats;
    }
  | {
      kind: "eval.stats";
      kv: 1;
      payload: EvalStats;
    }
  | {
      kind: "fonts.fetch";
      kv: 1;
      payload: FontsFetch;
    }
  | {
      kind: "storage.state";
      kv: 1;
      payload: StorageState;
    }
  | {
      kind: "plugin.lifecycle";
      kv: 1;
      payload: PluginLifecycle;
    }
  | {
      kind: "registry.refresh";
      kv: 1;
      payload: RegistryRefresh;
    }
  | {
      kind: "plugin.stats";
      kv: 1;
      payload: PluginStats;
    }
  | {
      kind: "plugin.exit";
      kv: 1;
      payload: PluginExit;
    }
  | {
      kind: "plugin.command";
      kv: 1;
      payload: PluginCommand;
    }
  | {
      kind: "plugin.file";
      kv: 1;
      payload: PluginFileEvent;
    }
  | {
      kind: "plugin.ui";
      kv: 1;
      payload: PluginUiEvent;
    }
  | {
      kind: "analysis.run";
      kv: 1;
      payload: AnalysisRun;
    }
  | {
      kind: "model.fetch";
      kv: 2;
      payload: ModelFetch;
    }
  | {
      kind: "error.internal";
      kv: 1;
      payload: ErrorInternal;
    }
  | {
      kind: "error.panic";
      kv: 1;
      payload: ErrorPanic;
    }
  | {
      kind: "job.done";
      kv: 2;
      payload: JobDone;
    }
  | {
      kind: "worker.exit";
      kv: 2;
      payload: WorkerExit;
    }
  | {
      kind: "library.scan";
      kv: 1;
      payload: LibraryScan;
    }
  | {
      kind: "sandbox.unconfined";
      kv: 1;
      payload: SandboxUnconfined;
    }
  | {
      kind: "auth.pair";
      kv: 1;
      payload: AuthPair;
    }
  | {
      kind: "agent.session";
      kv: 1;
      payload: AgentSession;
    }
  | {
      kind: "agent.turn";
      kv: 1;
      payload: AgentTurn;
    }
  | {
      kind: "agent.toolCall";
      kv: 2;
      payload: AgentToolCall;
    }
  | {
      kind: "agent.toolResult";
      kv: 1;
      payload: AgentToolResult;
    }
  | {
      kind: "agent.approval";
      kv: 1;
      payload: AgentApproval;
    }
  | {
      kind: "ui.action";
      kv: 0;
      payload: UiAction;
    }
  | {
      kind: "review.verdict";
      kv: 1;
      payload: ReviewVerdict;
    }
  | {
      kind: "media.capabilities";
      kv: 4;
      payload: MediaCapabilitiesEvent;
    }
  | {
      kind: "render.stats";
      kv: 1;
      payload: RenderStats;
    }
  | {
      kind: "preview.stats";
      kv: 0;
      payload: PreviewStats;
    }
  | {
      kind: "render.sample";
      kv: 0;
      payload: RenderSample;
    };
/**
 * Where an export may be committed (6E Task 14 review B1): set for an agent's or an MCP
 * principal's export, whose destination's real folder must lie inside the project's real
 * folder (no library root, no link out), at preflight and again at the commit; absent: a
 * person's, anywhere but the protected folders (Decision 17).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportConfine".
 */
export type ExportConfine = "project";
/**
 * Why a render runs (Decision 1): the policy purpose, the default destination
 * (`workspace/shared/exports/` or `workspace/shared/qa/`) and the journal.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderPurpose".
 */
export type RenderPurpose = "export" | "qaRender";
/**
 * An expression's operators: the keys a node object may have.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExprOp".
 */
export type ExprOp = "path" | "eq" | "ne" | "lt" | "le" | "gt" | "ge" | "and" | "or" | "not";
/**
 * What is wrong with an expression's form.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExprProblem".
 */
export type ExprProblem = "operator" | "shape" | "nodes" | "depth" | "path" | "liveSource";
/**
 * A host-API feature id, `<area>:<name>` (`kind:commands`, `call:media.pcm`). It decodes from
 * any string so a manifest's `requires` reports a bad entry at its index
 * (`PLUGIN_MANIFEST_INVALID {path: /requires/<i>, reason: featureId}`); `FeatureId::parse` and
 * `is_valid` check the grammar.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FeatureId".
 */
export type FeatureId = string;
/**
 * A feed's pixels.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FeedFormat".
 */
export type FeedFormat = "rgb8" | "gray8";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Handle".
 */
export type Handle = string;
/**
 * A `plugin.file` v1 job's answer, one per direction.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileResult".
 */
export type FileResult =
  | {
      direction: "import";
      tx: FileTx;
    }
  | {
      direction: "export";
      files: FileOutput[];
    }
  | {
      direction: "publish";
      receipt: FileReceipt;
    };
/**
 * A catalog file's state in this server (Decision 34); `kind` says which.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileState".
 */
export type FileState =
  | {
      kind: "cached";
    }
  | {
      kind: "missing";
    }
  | {
      kind: "queued";
    }
  | {
      bytes: number;
      kind: "fetching";
      total: number;
    }
  | {
      kind: "failed";
      reason: string;
      /**
       * When the next fetch may start, ms since the Unix epoch (`retryAt`: the output
       * conventions, #571).
       */
      retryAt: number;
    };
/**
 * A decoded picture's memory layout.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PixelFormat".
 */
export type PixelFormat =
  ("rgba8" | "rgba16f") | "nv12" | "p010" | "i420" | "i420p10" | "i422" | "i422p10" | "i444" | "i444p10";
/**
 * An input's name: `<scheme>:<id>`, or `fonts` (module docs). The id is non-empty and holds no
 * `/`, `\`, NUL or control character (the path rules `fin-jobs` states for plugin handles);
 * the whole name is at most [`INPUT_NAME_MAX`] bytes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InputName".
 */
export type InputName = string;
/**
 * Rate control: a VBR target (100 kb/s – 400 Mb/s), or one from the output's pixels a second
 * (`bppMilli / 1000 × width × height × rate`) clamped to `[minBps, maxBps]`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RcRule".
 */
export type RcRule =
  | {
      vbr: {
        bps: number;
      };
    }
  | {
      vbrPerPixel: {
        bppMilli: number;
        maxBps: number;
        minBps: number;
      };
    };
/**
 * The template frame: a fixed even size (64–8192 each way), or the timeline's resolution
 * rounded down to even (`export/fit.rs`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SizeRule".
 */
export type SizeRule =
  | "timeline"
  | {
      fixed: {
        height: number;
        width: number;
      };
    };
/**
 * The item kinds, as they appear in plans.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemKind".
 */
export type ItemKind = ("clip" | "caption" | "graphic" | "image" | "adjustment" | "nested") | "generator";
/**
 * Where an entry's coverage comes from, resolved.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskSourcePlan".
 */
export type MaskSourcePlan =
  | {
      kind: "matte";
      matte: string;
      time: Rational;
    }
  | {
      /**
       * @minItems 2
       * @maxItems 2
       */
      center: [number, number];
      kind: "shape";
      radius: number;
      rotation: number;
      shape: ShapeKind;
      /**
       * @minItems 2
       * @maxItems 2
       */
      size: [number, number];
    }
  | {
      channel: MatteChannel;
      kind: "track";
      track: string;
    }
  | {
      kind: "unknown";
      name: string;
    };
/**
 * Which side of a transition a layer is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Role".
 */
export type Role = "out" | "in";
/**
 * Which frames a feed holds ([`crate::frames`]' sampling rules).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesSample".
 */
export type FramesSample =
  | {
      times: {
        times: Rational[];
      };
    }
  | {
      stride: {
        everyFrames: number;
      };
    }
  | {
      rate: {
        fps: Rational;
      };
    };
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FsAccess".
 */
export type FsAccess = "read" | "readWrite";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FsScope".
 */
export type FsScope = "pluginData";
/**
 * What a job may do under a handle.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HandleAccess".
 */
export type HandleAccess = "read" | "readWrite";
/**
 * What a handle is: a directory or a single file.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HandleKind".
 */
export type HandleKind = "dir" | "file";
/**
 * Where [`ProbeDeepResult::hdr`] came from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HdrSource".
 */
export type HdrSource = "container" | "sei" | "containerAndSei";
/**
 * A helper's kind.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HelperKind".
 */
export type HelperKind = "codec" | "plugin";
/**
 * What a process is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HelloRole".
 */
export type HelloRole = "worker" | "helper";
/**
 * The placement outcome of one restored item.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlacementOutcome".
 */
export type PlacementOutcome = "clean" | "relocated" | "conflict";
/**
 * The session's harness as the hook protocol carries it: one this build knows, or a newer
 * host's kept as sent (review of audit PLUG-1: a new harness must not fail an older plugin's
 * decode, which would fail its blocking hooks closed). fin-core's [`Harness`] stays closed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookHarness".
 */
export type HookHarness = Harness | string;
/**
 * The session's mode as the hook protocol carries it: as [`HookHarness`], for [`AgentMode`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookMode".
 */
export type HookMode = AgentMode | string;
/**
 * A hook's answer (Decision 2): one JSON object on stdout, or a `plugin.hook` job's result.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookReply".
 */
export type HookReply =
  | {
      reply: "allow";
    }
  | {
      reason: string;
      reply: "block";
    }
  | {
      reply: "context";
      text: string;
    };
/**
 * The host methods: host API 1.1's and 8C's.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HostMethod".
 */
export type HostMethod =
  | "project.snapshot"
  | "project.view"
  | "net.fetch"
  | "net.read"
  | "log"
  | "media.pcm"
  | "analysis.get"
  | "analysis.find"
  | "job.submit"
  | "ui.state.set"
  | "ui.notify"
  | "ui.reveal";
/**
 * A message from the host to a worker or a helper.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HostMsg".
 */
export type HostMsg =
  | (Start & {
      t: "start";
    })
  | {
      job: string;
      reason: CancelReason;
      t: "cancel";
    }
  | {
      t: "shutdown";
    }
  | (Attach & {
      t: "attach";
    })
  | {
      error?: JobError;
      id: number;
      t: "reply";
      value?: unknown;
    }
  | {
      t: "promote";
    };
/**
 * How the engine may retry after a worker `error` (Decision 31).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Retry".
 */
export type Retry = "never" | "backoff" | "fresh";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HttpMethod".
 */
export type HttpMethod = "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE";
/**
 * A file or a directory.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InputKind".
 */
export type InputKind = "file" | "dir";
/**
 * Where the server takes an input from. An asset's location is given for the `project`,
 * `library` and `folder` roots; a `legacy` asset says only `legacy` (its stored schema-8 string,
 * often absolute, stays in the host's model, which the host looks up).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InputSource".
 */
export type InputSource =
  | {
      asset: string;
      legacy?: boolean;
      location?: AssetLocation;
      type: "asset";
    }
  | {
      asset: string;
      legacy?: boolean;
      location?: AssetLocation;
      /**
       * The SHA-256 the font asset pins.
       */
      sha256: string;
      type: "font";
    }
  | {
      entry: CacheEntry;
      key: string;
      type: "cache";
    }
  | {
      library: string;
      /**
       * `fin-library`'s `RawRel`: `{components: [<base64>]}`.
       */
      rel: unknown;
      type: "library";
    }
  | {
      type: "fonts";
    };
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanAction".
 */
export type PlanAction = "install" | "update" | "downgrade";
/**
 * One permission, tagged by `perm`. The set is closed: an unknown `perm` or field fails the
 * parse (a unit permission with any other field too, which serde's tagged enums allow).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Permission".
 */
export type Permission =
  | {
      perm: "project:read";
    }
  | {
      perm: "project:write";
    }
  | {
      perm: "media:read";
    }
  | {
      perm: "media:file";
    }
  | {
      perm: "jobs:submit";
    }
  | {
      perm: "gpu";
    }
  | {
      origins: Origin[];
      perm: "net";
    }
  | {
      mode: SecretMode;
      names: string[];
      perm: "secrets";
    }
  | {
      access: FsAccess;
      perm: "fs";
      scope: FsScope;
    }
  | {
      hooks: string[];
      perm: "hooks:observe";
    }
  | {
      hooks: string[];
      perm: "hooks:modify";
    };
/**
 * `https://host[:port]`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Origin".
 */
export type Origin = string;
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SecretMode".
 */
export type SecretMode = "brokered" | "raw";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LicenceClass".
 */
export type LicenceClass = "permissive" | "weakCopyleft" | "copyleft" | "nonCommercial" | "unknown";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Risk".
 */
export type Risk = "low" | "medium" | "high";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginKind".
 */
export type PluginKind = "content" | "code";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SourceKind".
 */
export type SourceKind = "bundled" | "registry" | "dev";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostKillTree".
 */
export type JobHostKillTree = "jobObject" | "cgroup" | "processGroup";
/**
 * A sandbox profile's state on this host.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostProfileState".
 */
export type JobHostProfileState = "enforced" | "disabled" | "unavailable";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostCgroups".
 */
export type JobHostCgroups = "auto" | "off";
/**
 * What the host reports. Per process: `spawned` (its `spawn` has resolved), `hello`, its
 * messages and `stderr` lines, then `exit`; `groupEmpty` follows the last `exit` of a group.
 * `progress` is coalesced (at most every 250 ms, the newest value, and always before the
 * next other message); `alive` never arrives. `memory` (the worker group's bytes) comes with
 * `ready` only.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostEvent".
 */
export type JobHostEvent =
  | {
      group: number;
      proc: number;
      type: "spawned";
    }
  | {
      hello: Hello;
      proc: number;
      type: "hello";
    }
  | {
      memory?: number;
      msg: WorkerMsg;
      proc: number;
      type: "message";
    }
  | {
      line: string;
      proc: number;
      type: "stderr";
    }
  | {
      info: JobHostExitInfo;
      proc: number;
      type: "exit";
    }
  | {
      group: number;
      type: "groupEmpty";
    }
  | {
      proc: number;
      type: "abandonedExit";
    };
/**
 * A message from a worker or a helper to its host. Any message counts as alive.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkerMsg".
 */
export type WorkerMsg =
  | (Hello & {
      t: "hello";
    })
  | {
      item: string;
      job: string;
      t: "begin";
    }
  | {
      error?: JobError;
      item: string;
      job: string;
      t: "item";
      value?: unknown;
    }
  | (Progress & {
      t: "progress";
    })
  | {
      data: unknown;
      job: string;
      t: "checkpoint";
    }
  | {
      t: "alive";
    }
  | {
      job: string;
      t: "result";
      value: unknown;
    }
  | {
      error: JobError;
      itemErrors?: ItemError[];
      job: string;
      t: "error";
    }
  | {
      t: "ready";
    }
  | {
      job?: string;
      kind: string;
      payload: unknown;
      t: "diag";
    }
  | {
      id: number;
      method: string;
      params: unknown;
      t: "call";
    };
/**
 * The unit of a progress figure.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProgressUnit".
 */
export type ProgressUnit = "bytes" | "items" | "frames" | "seconds";
/**
 * An `exit` event's facts.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostExitInfo".
 */
export type JobHostExitInfo = {
  /**
   * The exit code (Windows: the NTSTATUS or code; a process the host killed: 137).
   */
  code?: number;
  /**
   * Processes in the group the host did not start.
   */
  foreign?: number;
  lifetimeMs: number;
  memoryPeak?: number;
  /**
   * Lower case without `SIG` (fin-core's `SIGNALS`; `other` outside them). Never on Windows.
   */
  signal?: string;
  /**
   * The last 8 KiB of stderr.
   */
  stderrTail: string;
} & JobHostExitInfo1;
export type JobHostExitInfo1 =
  | {
      reason: "exited";
    }
  | {
      kill: JobHostKillReason;
      reason: "killed";
    }
  | {
      reason: "hung";
    }
  | {
      reason: "stalled";
    }
  | {
      reason: "timedOut";
    }
  | {
      reason: "oom";
    }
  | {
      reason: "resourceFault";
    }
  | {
      reason: "protocolError";
      what: string;
    }
  | {
      expected: string;
      got: string;
      reason: "protocolMismatch";
    }
  | {
      host: string;
      plugin: string;
      reason: "pluginProtocol";
    }
  | {
      reason: "noHello";
    }
  | {
      reason: "spawnFailed";
      what: string;
    }
  | {
      reason: "abandoned";
    };
/**
 * Why the host killed a group.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostKillReason".
 */
export type JobHostKillReason =
  "cancel" | "shutdown" | "recycle" | "idleExpired" | "helperFailed" | "jobEnded" | "hung" | "test";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostQos".
 */
export type JobHostQos = "normal" | "utility" | "background";
/**
 * Which projects or libraries a job reaches: `"all"` or a list of ids.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Reach".
 */
export type Reach = ReachAll | string[];
/**
 * `"all"`: every project (or library) of this server.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReachAll".
 */
export type ReachAll = "all";
/**
 * A sub-project 5 scope a plugin job may hold, each from one permission (spec §3.7):
 * `project:read` → `project.read`; `project:write` → `project.write` (only the `tx.commit` of
 * the command's returned transaction); `media:read` → `library.read` (and asset reads);
 * `jobs:submit` → `jobs.submit` (the plugin's own kinds only, 8C).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginScope".
 */
export type PluginScope = "project.read" | "project.write" | "library.read" | "jobs.submit";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnProfile".
 */
export type JobSpawnProfile = "worker" | "plugin";
/**
 * `bundled`: `fin-workers`, `fin-analyze` or `fin-sandbox-exec` in `binaryDir`; `path`: plugin processes only.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnProgram".
 */
export type JobSpawnProgram =
  | {
      bundled: string;
    }
  | {
      path: string;
    };
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnRole".
 */
export type JobSpawnRole = "worker" | "helper";
/**
 * Why [`resolve_ui_layout`] fell back to [`default_layout`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LayoutFallbackReason".
 */
export type LayoutFallbackReason = "unset" | "invalidRef" | "unknownRef";
/**
 * What a scan lists (`WalkMode`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryScanMode".
 */
export type LibraryScanMode = "full" | "dirs" | "poll";
/**
 * Something the listen could not hear as planned; never a failure.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenNote".
 */
export type ListenNote =
  | {
      asset: string;
      code: "missingSource";
      reason: string;
    }
  | {
      code: "STRETCH_EXTREME";
      item: string;
      speed: Rational;
    }
  | {
      code: "skippedEffect";
      effect: string;
      item: string;
      kind: string;
    }
  | {
      asset: string;
      code: "nonFinite";
      samples: number;
    };
/**
 * The shipped OS and architecture pairs (the triples of `deny.toml`), in Node's spelling.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Platform".
 */
export type Platform = "darwin-arm64" | "darwin-x64" | "linux-x64" | "linux-arm64" | "win32-x64" | "win32-arm64";
/**
 * Why a token is locked and unthemeable (fc §5.6, §5.16, U5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LockedCategory".
 */
export type LockedCategory = "trustDialog" | "attributionChrome" | "destructive" | "focusRing";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LogLevel".
 */
export type LogLevel = "debug" | "info" | "warn" | "error";
/**
 * Why a frame carries a [`LookNotice`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookNoticeReason".
 */
export type LookNoticeReason = "originalOffline";
/**
 * What a look frame's pictures were read from (plan 6B-1 Task 16).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookSource".
 */
export type LookSource = "proxy" | "original";
/**
 * `@<publisher>/<name>` (8A Decision 2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginId".
 */
export type PluginId = string;
/**
 * How a code plugin runs (spec §3.2). `python` and `wasm` are after v1.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Runtime".
 */
export type Runtime =
  | {
      exec: {
        "darwin-arm64"?: string;
        "darwin-x64"?: string;
        "linux-arm64"?: string;
        "linux-x64"?: string;
        "win32-arm64"?: string;
        "win32-x64"?: string;
      };
      type: "native";
    }
  | {
      main: string;
      node: string;
      type: "node";
    };
/**
 * The codec of a proxy (Decision 5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyCodec".
 */
export type ProxyCodec = "h264" | "av1";
/**
 * A proxy tier (spec §7.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyTier".
 */
export type ProxyTier = "540" | "1080";
/**
 * The mark sets of a transcript. 8D reserves [`RESERVED_MARK_SETS`] for its artifacts.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MarkSet".
 */
export type MarkSet = "words" | "segments" | "silences" | "fillers";
/**
 * The OS confinement the worker applied to itself (spec §3.5.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkerSandbox".
 */
export type WorkerSandbox = "none" | "landlock" | "worker";
/**
 * Where a model stands: being downloaded, being hashed, usable, or failed (its files deleted,
 * fetched again by the next trigger).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelState".
 */
export type ModelState = "fetching" | "verifying" | "ready" | "failed";
/**
 * The state of an asset's original file, as the worker's opener would find it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "OriginalState".
 */
export type OriginalState = "ok" | "missing" | "link" | "cloudOnly" | "escapes" | "changed" | "io" | "unmapped";
/**
 * An OS a build targets: what a build has code for differs by OS (6E plan Task 3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Os".
 */
export type Os = "linux" | "macos" | "windows";
/**
 * Where a parameter lives. An effect's paths are `<kind>.<param>`; on an item they are
 * addressed as `effects.<fx>.<param>`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Scope".
 */
export type Scope =
  | {
      kinds: string[];
      type: "item";
    }
  | {
      kind: string;
      type: "effect";
    }
  | {
      type: "track";
    }
  | {
      type: "timeline";
    }
  | {
      type: "marker";
    }
  | {
      type: "style";
    };
/**
 * A parameter's value type. Times and rationals are canonical rational text (`"1/2"`),
 * colours `#rrggbb` or `#rrggbbaa` (lowercase), enums their names; a size is whole pixels as
 * a `vec2`; an asset reference is `{"asset": id}` of one of `kinds`. Ranges are inclusive.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ParamType".
 */
export type ParamType =
  | {
      max: number;
      min: number;
      type: "number";
    }
  | {
      type: "bool";
    }
  | {
      type: "enum";
      values: string[];
    }
  | {
      type: "color";
    }
  | {
      /**
       * @minItems 2
       * @maxItems 2
       */
      max: [number, number];
      /**
       * @minItems 2
       * @maxItems 2
       */
      min: [number, number];
      type: "vec2";
    }
  | {
      min?: string | null;
      type: "time";
    }
  | {
      max: string;
      min: string;
      type: "rational";
    }
  | {
      max: number;
      min: number;
      type: "size";
    }
  | {
      maxLen: number;
      type: "text";
    }
  | {
      kinds: string[];
      type: "assetRef";
    };
/**
 * The kinds of entity a patch upserts or removes, in the order a patch lists them.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PatchKind".
 */
export type PatchKind = "asset" | "bin" | "style" | "timeline" | "track" | "item";
/**
 * What a record does (spec §4.2). Sub-project 4A writes only edits; 4B adds the rest up to
 * `branchSet`; 5E adds `drop` (durable rejections, sub-project 5 spec §8.3); #639 adds
 * `present` (a merge's mark of what it left out as already present, record format 5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RecordKind".
 */
export type RecordKind =
  | "edit"
  | "undo"
  | "redo"
  | "merge"
  | "cherryPick"
  | "revert"
  | "checkpoint"
  | "branch"
  | "branchSet"
  | "drop"
  | "present";
/**
 * One entity's whole value after a change, tagged by `kind`. An item names its track, a track
 * its timeline; a track lists its items and a timeline its tracks by id, in order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Upsert".
 */
export type Upsert =
  | {
      id: string;
      kind: "asset";
      value: Asset;
    }
  | {
      id: string;
      kind: "bin";
      value: Bin;
    }
  | {
      id: string;
      kind: "style";
      value: CaptionStyle;
    }
  | {
      id: string;
      kind: "timeline";
      tracks: string[];
      value: PatchTimeline;
    }
  | {
      id: string;
      items: string[];
      kind: "track";
      timeline: string;
      value: PatchTrack;
    }
  | {
      id: string;
      kind: "item";
      track: string;
      value: Item;
    };
/**
 * A feed's channels: one, or two interleaved `L R`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PcmLayout".
 */
export type PcmLayout = "mono" | "stereo";
/**
 * Which PCM feed (Decision 7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PcmRecipe".
 */
export type PcmRecipe = "pcm48" | "pcm16m";
/**
 * What happened since the last drain; an open union for its readers (arch D39).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingEvent".
 */
export type PendingEvent =
  | {
      bindings: {
        [k: string]: string;
      };
      rev: number;
      txId: string;
      type: "resolved";
    }
  | {
      txId: string;
      type: "rebased";
    }
  | {
      because?: string;
      error: CoreError;
      txId: string;
      type: "dropped";
    };
/**
 * Where a pending transaction is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingState".
 */
export type PendingState = "queued" | "sent" | "sentUnpredicted";
/**
 * A cloud placeholder (Decision 12): catalogued from metadata only, never opened unless the
 * library has `hydrate`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Placeholder".
 */
export type Placeholder =
  "dataless" | "icloudStub" | "nextcloud" | "owncloud" | "recallOnOpen" | "recallOnData" | "offline" | "unpinned";
/**
 * What a file command's run answered, by direction.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileRunResult".
 */
export type PluginFileRunResult =
  | {
      direction: "import";
      result: PluginFileImported;
    }
  | {
      direction: "export";
      files: FilePlaced[];
    };
/**
 * A permission that lets a plugin send data out (`where.pluginHolds`, 8J Task 4).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginHold".
 */
export type PluginHold = "net" | "secrets";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Severity".
 */
export type Severity = "low" | "medium" | "high" | "critical";
/**
 * `plugin.ui.confirm {actionRef | instance, token}` (the shell's connection only): runs the
 * write the token binds, once.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiConfirmRequest".
 */
export type PluginUiConfirmRequest = UiConfirmRef | UiConfirmInstance;
/**
 * Why a surface was left out of the answer.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiSkipReason".
 */
export type UiSkipReason = "kindUnsupported" | "UI_TOOL_GESTURE_UNSUPPORTED" | "surfaceAbsent";
/**
 * One reveal argument: an id, or a list of ids.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RevealArg".
 */
export type RevealArg = string | string[];
/**
 * One item of `plugin.ui.subscribe`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiStreamItem".
 */
export type PluginUiStreamItem =
  | {
      kind: "toast";
      origin: UiOrigin;
      plugin: string;
      projectId: string;
      toast: string;
    }
  | {
      args?: {
        [k: string]: RevealArg;
      };
      branch: string;
      kind: "reveal";
      mode: RevealMode;
      origin: UiOrigin;
      plugin: string;
      projectId: string;
      reveal: string;
      surface: string;
    }
  | {
      branch: string;
      documentJson: string;
      kind: "stateChanged";
      plugin: string;
      projectId: string;
      surface: string;
    };
/**
 * Whose call raised a toast or reveal, as the server recorded it: a person's (the console, a
 * paired device), an agent session's, or anyone else's (`fin`, an MCP client, the server's own).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiOrigin".
 */
export type UiOrigin = "person" | "agent" | "other";
/**
 * How a client shows a reveal: a person's own reveal opens the surface on that person's own
 * connections; every other viewer, and anyone else's reveal, gets a host-drawn suggestion naming
 * the plugin, which never takes focus (fc §5.7, §5.15).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RevealMode".
 */
export type RevealMode = "open" | "suggest";
/**
 * A parameter's default: an integer, or text (an `int`'s digits, an enum's value).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PromptDefault".
 */
export type PromptDefault = number | string;
/**
 * The codec of a proxy's audio (spec §7.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyAudioCodec".
 */
export type ProxyAudioCodec = "opus";
/**
 * What a proxy's key says of the source's audio (6C Task 20 review): none, one this build
 * has no decoder for, or one a decoder of a class decodes. It is read from this build's static
 * tables ([`audio_decoder_for_proxy`] over [`AUDIO_BACKENDS`]), not from what the machine can do
 * at run time. So a **build** whose tables gain a decoder for the codec or container (as AAC
 * on macOS and Windows did with 6C Tasks 15–16; WebM audio) changes the key, and a video-only entry
 * made without it is made again. What does **not** change the key: a decoder the tables list
 * but the machine lacks or refuses at run time (Media Foundation's AAC on Windows N without the
 * Media Feature Pack; a profile such as HE-AAC that the listed decoder refuses), and a corrupt
 * track. Those key as decodable, their proxy is video only (`audioSkipped`), and a plugin or
 * feature pack installed later does not refresh it. Keying on the capability report's audio
 * decode rows instead is 6C Task 17's.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxySourceAudio".
 */
export type ProxySourceAudio =
  | "none"
  | "unavailable"
  | {
      decoded: VendorClass;
    };
/**
 * What to purge (`fin diagnostics purge`, `diagnostics.purge`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PurgeSelector".
 */
export type PurgeSelector =
  | "all"
  | {
      project: string;
    }
  | {
      before: number;
    };
/**
 * Why [`resolve_ui_theme`] fell back to the built-in base theme.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThemeFallbackReason".
 */
export type ThemeFallbackReason = "unset" | "invalidRef" | "unknownRef";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RuleEffect".
 */
export type RuleEffect = "allow" | "ask" | "deny";
/**
 * A root's state (Decision 17): `online` carries the identity measured now (its key may
 * differ from the stored one when the change was confirmed harmless); every other state
 * puts the library offline with its catalog intact (Decision 18).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RootState".
 */
export type RootState =
  | {
      caseSensitive: boolean;
      devId: string;
      enumeration: string;
      key: string;
      kind: string;
      mountRoot: boolean;
      remote: boolean;
      rootFileId?: string;
      sample: SampleEntry[];
      state: "online";
    }
  | {
      code: string;
      state: "unreachable";
    }
  | {
      state: "unmounted";
    }
  | {
      key: string;
      state: "volumeChanged";
    }
  | {
      state: "empty";
    }
  | {
      state: "timeout";
    };
/**
 * Whether `fin-sandbox-exec` can hide Unix sockets from `agent` and `hook` processes in a user
 * and mount namespace on this host (plan 7C Decision 26). Only the launcher binary can tell
 * (an AppArmor profile attaches to it by path), so `finisherd` asks it: `--probe`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxNamespaces".
 */
export type SandboxNamespaces =
  | {
      kind: "available";
    }
  | {
      kind: "unavailable";
      reason: string;
    }
  | {
      kind: "notApplicable";
    };
/**
 * What a profile gets on this host.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxMechanism".
 */
export type SandboxMechanism =
  | {
      detail: string;
      kind: "enforced";
    }
  | {
      kind: "disabled";
      reason: UnconfinedReason;
    }
  | {
      kind: "unavailable";
      need: string;
    };
/**
 * Whether the no-network WFP filter (#441, `windows::wfp`) is installed on this host. Without
 * it a container without `internetClient` is still refused every connection, but can tell an
 * open port of the host from a closed one: `finisherd` warns `SANDBOX_NETWORK_UNFILTERED`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxNetworkFilter".
 */
export type SandboxNetworkFilter =
  | {
      kind: "installed";
    }
  | {
      kind: "missing";
    }
  | {
      kind: "unreadable";
      reason: string;
    }
  | {
      kind: "notApplicable";
    };
/**
 * The four profiles (spec §8.10). `SandboxProfile` in TypeScript.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxProfile".
 */
export type SandboxProfile = "agent" | "hook" | "worker" | "plugin";
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SavedPromptParamType".
 */
export type SavedPromptParamType = "int" | "string" | "enum";
/**
 * What started the session.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionTrigger".
 */
export type SessionTrigger = "user" | "savedPrompt" | "subagent" | "hook" | "eval";
/**
 * A layer a setting may be set in (§3.12; owner answer 3 names the spec body's `workspace`
 * layer `server`, which the decoder still accepts).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SettingScope".
 */
export type SettingScope = "server" | "user" | "project";
/**
 * What a setting's value is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SettingType".
 */
export type SettingType = ("bool" | "int" | "number") | "string" | "enum" | "secretRef";
/**
 * A contribution kind's stability mark (fc §3.14): a manifest contributing a `preview` kind
 * lists it in its `preview` key, and its install plan warns `previewApi {kinds}`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Stability".
 */
export type Stability = "stable" | "preview";
/**
 * Where an undo takes a unit's inverse from ([`UnitEntry::source`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UnitSource".
 */
export type UnitSource =
  | {
      kind: "records";
    }
  | {
      kind: "redo";
      txId: string;
    };
/**
 * How `test.crash` dies: `abort`, `SIGSEGV`/an access violation, `SIGBUS`/
 * `EXCEPTION_IN_PAGE_ERROR`, Windows `__fastfail`, `exit(3)`, or by allocating until its
 * group's memory limit kills it (`oom`; it aborts past 2 GiB).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCrashHow".
 */
export type TestCrashHow = "abort" | "segv" | "bus" | "fastfail" | "exit" | "oom";
/**
 * `test.spawn`: the grandchild stays in the group or leaves it with `setsid`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestDetach".
 */
export type TestDetach = "none" | "setsid";
/**
 * What `test.echo` reports about its own process.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestEchoReport".
 */
export type TestEchoReport = "pid" | "env" | "args" | "fds" | "cwd" | "pdeathsig" | "nice" | "cgroup";
/**
 * `test.garbage`: the protocol violation to commit.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestGarbage".
 */
export type TestGarbage = "json" | "seq" | "long" | "otherJob" | "unknownType";
/**
 * The test helper's behaviour (`fin-workers --helper test:<behaviour>`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestHelperBehaviour".
 */
export type TestHelperBehaviour = "ok" | "exitEarly" | "hang" | "spawn" | "call";
/**
 * What `media.thumbs` makes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbsMode".
 */
export type ThumbsMode =
  | {
      thumbs: {
        maxSide: number;
        times: Rational[];
      };
    }
  | {
      strip: {
        /**
         * 0 in a plan request: the host fills it from the duration.
         */
        sprites?: number;
        tileHeight: number;
      };
    };
/**
 * High-level group of a themeable token role (fc §5.6).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TokenCategory".
 */
export type TokenCategory = "color" | "typography" | "radius" | "density" | "motion";
/**
 * Value grammar a token role accepts.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TokenKind".
 */
export type TokenKind = "color" | "fontFamily" | "dimension" | "ratio" | "durationMs" | "bool";
/**
 * How a word's times were found.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WordTiming".
 */
export type WordTiming = "aligned" | "interpolated" | "asr";
/**
 * Single-pass views one window draws per frame (fc §5.13, plan 8H ruling 14): a pass count, not a cost bound.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ViewPassesPerWindow".
 */
export type ViewPassesPerWindow = 8;
/**
 * What a view runs over.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ViewSource".
 */
export type ViewSource = "preview" | "item";
/**
 * Where the peaks were made from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WaveFrom".
 */
export type WaveFrom = "pcm48" | "decode";
/**
 * The model's weights class, from the catalogue at the time (§12.7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Weights".
 */
export type Weights = "open" | "closed" | "unknown";
/**
 * What one worker serves.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkerScope".
 */
export type WorkerScope =
  | {
      /**
       * `<serverData>/jobs/<jobId>`.
       */
      jobDir: string;
      kind: "cold";
      /**
       * The manifest's sources, per file where the OS allows it (read-only).
       */
      sources?: string[];
    }
  | {
      kind: "warm";
      /**
       * The project's `sources/` and the library roots it references (read-only).
       */
      libraryRoots?: string[];
      /**
       * `<serverData>/jobs/<name>`.
       */
      workerDir: string;
    }
  | {
      /**
       * `<jobDir>/helpers/<id>`; the input's `tmp` is its `tmp/`.
       */
      helperDir: string;
      /**
       * The job directory: `<serverData>/jobs/<jobId>` (cold) or
       * `<serverData>/jobs/warm-…/jobs/<jobId>` (a warm worker's visiting job).
       */
      jobDir: string;
      kind: "helper";
      /**
       * Its read files (under `<jobDir>/in/`), one rule per file.
       */
      read?: string[];
      /**
       * Its write and read-write files (under `<jobDir>/out/`), one rule per file.
       */
      write?: string[];
    };
/**
 * A workflow argument expression (fc §3.9, Decision 9): a JSON literal (no `${...}`/`{{...}}` templates or nested `$`-prefixed keys), `{"$ref": "params.<name>" | "steps.<i>.<output>"}`, or a flat comparison `{"$eq"|"$ne"|"$lt"|"$le"|"$gt"|"$ge": [a, b]}` of two atoms.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowExpr".
 */
export type WorkflowExpr = unknown;
/**
 * Which branch a triggered workflow run branches from (plan 8L Decision 13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowTriggerBase".
 */
export type WorkflowTriggerBase = "event" | "main";
/**
 * Closed operator keys of a workflow expression object (Decision 9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowExprOp".
 */
export type WorkflowExprOp = "$ref" | "$eq" | "$ne" | "$lt" | "$le" | "$gt" | "$ge";
/**
 * What is wrong with a workflow expression at static validation.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowExprProblem".
 */
export type WorkflowExprProblem =
  | "template"
  | "operator"
  | "shape"
  | "depth"
  | "nodes"
  | "nestedComparison"
  | "ref"
  | "unknownParam"
  | "stepOrder"
  | "unknownOutput"
  | "typeMismatch";
/**
 * What happens when a workflow step fails (`on.fail`, default `stop`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowFailPolicy".
 */
export type WorkflowFailPolicy = "stop" | "continue";

export interface FinCore {
  [k: string]: unknown;
}
/**
 * What a person accepted with an approval, beyond the permissions (spec §5.3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Accept".
 */
export interface Accept {
  copyleft?: boolean;
  thirdPartyCode?: boolean;
}
/**
 * One allow ACE, inherited by the subtree unless `inherit` is false (the path alone).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AclGrant".
 */
export interface AclGrant {
  /**
   * Whether the subtree inherits the ACE (absent: true). False only for a job directory's
   * [`TRAVERSE`] entry (#870), so nothing below it gains access from it.
   */
  inherit?: boolean;
  mask: number;
  path: string;
  scope: AclScope;
  trustee: AclTrustee;
}
/**
 * `profiles.active` as a layer stores it: qualified profile ids, later entries winning.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ActiveProfiles".
 */
export interface ActiveProfiles {
  active: string[];
}
/**
 * Who caused an entry: a person, an agent (with its session and the tool call that ran
 * `fin`), a plugin or the system. `session` is the agent or UI session (`FIN_SESSION`), not
 * the envelope's process run; `call` is the harness's tool-call id (`FIN_CALL`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Actor".
 */
export interface Actor {
  call?: IdRef;
  kind: ActorKind;
  session?: IdRef;
}
/**
 * A GPU by numeric ids only (owner decision 7): never a name or driver string. This is the
 * wire and journal form; binding a session to an adapter (Windows' LUID, plan 6B-1 Task 6)
 * is `fin-codecs`' own, never serialised, so no per-boot id reaches a report.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AdapterId".
 */
export interface AdapterId {
  /**
   * The PCI device id.
   */
  deviceId: number;
  driverMajor?: number;
  /**
   * The PCI vendor id.
   */
  vendorId: number;
}
/**
 * A GPU by its numeric ids (owner decision 7): never a name or driver string.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AdapterIds".
 */
export interface AdapterIds {
  /**
   * The PCI device id.
   */
  deviceId: number;
  driverMajor?: number;
  /**
   * The PCI vendor id.
   */
  vendorId: number;
}
/**
 * The plan's agent-access question, present only when it is offered.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentAccess".
 */
export interface AgentAccess {
  /**
   * The installed version's record: `true` unasked, `false` ask; absent for a first install
   * or when the installed version held neither permission.
   */
  current?: boolean;
  /**
   * The new version holds `net` or `secrets`: the person may tick "agents may call this
   * plugin unasked" (`accept.agentsUnasked`).
   */
  offered: boolean;
  /**
   * The update widens what agents could reach unasked, so the record becomes ask unless the
   * person ticks again. Set whatever `current` is: the record may change before the approval.
   */
  reset?: boolean;
}
/**
 * `agent.approval`: an approval was answered or expired.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentApproval".
 */
export interface AgentApproval {
  approvalId: IdRef;
  by: DecidedBy;
  decision: ApprovalDecision;
  kind: StoredName;
  latencyMs: number;
  provenance?: Provenance;
  sessionId: IdRef;
  subject?: Body;
}
/**
 * A session's provenance, as the agent-trace store stamps it on every content entry that is
 * not a session or a turn (those carry the same fields flat).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Provenance".
 */
export interface Provenance {
  harness: StoredName;
  model: Name;
  modelHash?: Hashed;
  provider: Name;
  weights: StoredName;
}
/**
 * Large content, stored as a blob (Decision 20): its content address, its length and its
 * media type ([`names::MEDIA_TYPES`]). Allowed only inside a [`super::class::Content`] field
 * (`x-fin-blob` marks it for the schema checks and [`super::redact::blob_refs`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BlobRef".
 */
export interface BlobRef {
  bytes: number;
  hash: BlobHash;
  mediaType: Name;
}
/**
 * The plan's `agentContent`: present when the package contributes a role, saved prompt or
 * skill, or an update takes agent-facing files away.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentContent".
 */
export interface AgentContent {
  /**
   * An update's or downgrade's unified text diff of every agent-facing file that changed
   * (roles, saved prompts and skills, added and removed ones too); absent on a first
   * install and when none changed.
   */
  diff?: string;
  /**
   * With `diff_too_large`: the true size of the full text diff, which `diff` (a summary) is not.
   */
  diffBytes?: number;
  /**
   * The diff is more than [`MAX_DIFF_BYTES`], so `diff` is a summary of the changed files and
   * their sizes instead of their text. The update needs a person's approval all the same.
   */
  diffTooLarge?: boolean;
  /**
   * Set by `finisherd`, never here: the plan as a caller who is not a person present is shown
   * it, with `diff` left out and its size said (fc §6.3).
   */
  diffWithheld?: DiffWithheld;
  prompts: PlanPrompt[];
  roles: PlanRole[];
  skills: PlanSkill[];
}
/**
 * Why and how much of a plan's diff a caller was not shown.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DiffWithheld".
 */
export interface DiffWithheld {
  /**
   * The size of the withheld diff.
   */
  bytes: number;
  reason: DiffWithheldReason;
}
/**
 * A saved prompt: the role it starts and in which mode.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanPrompt".
 */
export interface PlanPrompt {
  budget?: PromptBudget;
  /**
   * `<plugin id>:<name>`.
   */
  id: string;
  mode: SessionMode;
  /**
   * The role as the prompt names it (a local name or a qualified id).
   */
  role: string;
}
/**
 * A saved prompt's budget: the session's limits (`0` allowed, as `agent.session.start`'s).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PromptBudget".
 */
export interface PromptBudget {
  modelCallsPerRun?: number;
  moneyMicros?: number;
  tokens?: number;
  toolCallsPerRun?: number;
  wallMs?: number;
}
/**
 * A role: what a session of it may do.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanRole".
 */
export interface PlanRole {
  budget: RoleBudget;
  /**
   * The role declares itself the critic (`critic: true`, 8J Task 5), so what it approves
   * counts as a review. The declaration, not the name.
   */
  critic: boolean;
  /**
   * `<plugin id>:<name>`, the id the role has once installed.
   */
  id: string;
  modeCeiling: SessionMode;
  models: RoleModels;
  /**
   * The roles it may start, absent when it may start none.
   */
  spawn?: RoleSpawn;
  title: string;
  /**
   * `tools.allow`.
   */
  tools: string[];
}
/**
 * The role's budget: lower than the server's defaults, never higher.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RoleBudget".
 */
export interface RoleBudget {
  modelCallsPerRun?: number;
  moneyMicros?: number;
  tokens?: number;
  toolCallsPerRun?: number;
  wallMs?: number;
}
/**
 * The model a session of the role uses when the starter names none, per harness (and preset).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RoleModels".
 */
export interface RoleModels {
  builtin?: string;
  claudeCode?: string;
  codex?: string;
  local?: string;
}
/**
 * The roles a session of this one may start as children.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RoleSpawn".
 */
export interface RoleSpawn {
  maxChildren?: number;
  roles: string[];
}
/**
 * A skill (a `fin guide` topic an agent can read).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanSkill".
 */
export interface PlanSkill {
  /**
   * `<plugin id>:<slug>`.
   */
  id: string;
  title: string;
}
/**
 * A CLI agent session (spec §8.1, §8.5, §8.6; plan 7C Decision 6, 7D Task 19).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentInput".
 */
export interface AgentInput {
  /**
   * The CLI's own home (spec §8.6.3, plan 7D Task 19): Claude Code's `~/.claude/` (or
   * `$CLAUDE_CONFIG_DIR`) and `~/.claude.json`, Codex's `~/.codex/` (or `$CODEX_HOME`), read
   * and written. Set only on the CLI process's own input (the adapters' CLI spawn and
   * detection's), never on a process Finisher's shell starts: each root is lifted from
   * `deny_read` for that process alone. Never on Windows until owner question O10 is answered.
   */
  cliHome?: string[];
  /**
   * Claude Code's CLI temporary directory (`CLAUDE_CODE_TMPDIR`, #189, judge decision
   * 2026-11-29): `<OS temp>/fin-cli-<hash of server data>/<sessionId>`, outside server data, read
   * and written by the session; nothing else of its parent. Absolute, never in a denied path.
   */
  cliTmp?: string;
  fin?: FinEndpoint;
  /**
   * `claudeCode`, `codex` or `fake`; the built-in agent needs no sandbox (spec §8.9).
   */
  harness: Harness;
  /**
   * The one program `program` starts itself, resolved (Codex's code-mode host, #831): another
   * file that may be granted inside the harness's own denied CLI home, on `program`'s terms (in
   * `toolchains`, a regular file with one link), and only where `program`'s Codex looks for
   * its host (`profile/codex_install.rs`); anywhere else it is an ordinary toolchain. The
   * launcher never execs it; finisherd checked its trust and identity first (`codex/host.ts`).
   */
  helper?: string;
  home: string;
  /**
   * The roots of the libraries the project references (read-only).
   */
  libraryRoots?: string[];
  mode: AgentMode;
  /**
   * The launched program's package manifest at its own path, never resolved (Codex's
   * `codex-package.json`, #831): Codex's resolver tests it to find its package, and so the
   * `helper` it starts. Only where `program`'s Codex looks for it (`<package>/codex-package.json`,
   * the package by the program's folder), never a toolchain, always granted as one regular
   * file (a file root); inside the harness's own denied CLI home also with one link, like
   * `helper`, and never in any other denied path.
   */
  packageManifest?: string;
  /**
   * The program this launch starts, resolved (links followed; Linux and macOS): the launcher
   * refuses an `argv[0]` that resolves to anything else, and execs this path. Only this file
   * (and `helper`), a regular file with one link, may be granted inside its harness's own
   * denied CLI home (`toolchains`; Codex's standalone install in `~/.codex`, #874).
   */
  program?: string;
  projectDir: string;
  /**
   * Secret files the user's environment names, denied like the sensitive home paths (#189:
   * `SOPS_AGE_KEY_FILE` from the login shell, read when the session opens). Absolute.
   */
  secretFiles?: string[];
  serverData: string;
  /**
   * `<serverData>/agents/<sessionId>`.
   */
  sessionDir: string;
  /**
   * One path component (it names `workspace/<sessionId>/` and `agents/<sessionId>/`).
   */
  sessionId: string;
  /**
   * `<projectDir>/workspace/shared`; written only outside `plan` mode.
   */
  sharedDir?: string;
  /**
   * The base toolchain list plus the harness's own (files and directories, read-only).
   */
  toolchains?: string[];
  /**
   * `<projectDir>/workspace/<sessionId>`.
   */
  workspaceDir: string;
}
/**
 * `agent.session`: a session started, resumed, was interrupted or ended.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentSession".
 */
export interface AgentSession {
  harness: StoredName;
  mode: AgentMode;
  model: Name;
  modelHash?: Hashed;
  parent?: IdRef;
  phase: SessionPhase;
  provider: Name;
  reason?: Code;
  role: Name;
  sessionId: IdRef;
  signIn?: SignIn;
  totals?: SessionTotals;
  trigger: StoredName;
  weights: StoredName;
}
/**
 * A session's totals at `ended`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionTotals".
 */
export interface SessionTotals {
  costMicros?: number;
  inputTokens: number;
  outputTokens: number;
  toolCalls: number;
  turns: number;
  txs: number;
  wallS: number;
}
/**
 * `agent.toolCall` (v2): the agent called a tool. `callId` is the `FIN_CALL` its `fin` run
 * carries.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentToolCall".
 */
export interface AgentToolCall {
  args?: Body;
  argsHash: Hashed;
  callId: IdRef;
  commands?: StoredName[];
  opaque?: boolean;
  provenance?: Provenance;
  tool: StoredName;
  turnId: IdRef;
}
/**
 * `agent.toolResult`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentToolResult".
 */
export interface AgentToolResult {
  attribution: Attribution;
  callId: IdRef;
  code?: Code;
  exit?: number;
  micros: number;
  ok: boolean;
  output?: Body;
  provenance?: Provenance;
  truncated?: boolean;
  /**
   * @maxItems 64
   */
  txIds?: IdRef[];
}
/**
 * `agent.turn`: one model call. Content (training only, in the agent-trace store): the
 * turn's new input messages, the output, and the system prompt and tool definitions, which
 * are always blobs so identical prompts are stored once.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AgentTurn".
 */
export interface AgentTurn {
  bodyBlake3?: Blake3Hex;
  bodyHash?: Hashed;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  capture: Capture;
  costBasis: CostBasis;
  costMicros?: number;
  harness: StoredName;
  images?: BlobRef[];
  inputTokens: number;
  latencyMs: number;
  messagesDelta?: Body;
  model: Name;
  modelHash?: Hashed;
  output?: Body;
  outputTokens: number;
  parentTurnId?: IdRef;
  provider: Name;
  purpose?: TurnPurpose;
  reasoningTokens: number;
  runId: IdRef;
  seq: number;
  stopReason: StopReason;
  system?: Body;
  systemHash?: Hashed;
  tools?: Body;
  toolsHash?: Hashed;
  ttftMs?: number;
  turnId: IdRef;
  upstream?: Name;
  upstreamHash?: Hashed;
  weights: StoredName;
}
/**
 * One alias kind as the TypeScript mirror and the reference page list it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AliasKindRow".
 */
export interface AliasKindRow {
  agentVisible: boolean;
  guarded: boolean;
  kind: AliasKind;
  projectSettable: boolean;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisCacheStatus".
 */
export interface AnalysisCacheStatus {
  /**
   * Entries per kind (kinds with none left out).
   */
  byKind: {
    [k: string]: number;
  };
  bytes: number;
  /**
   * `analysis.cacheMaxGiB` in bytes (default 2 GiB).
   */
  capBytes: number;
  entries: number;
  /**
   * Entries held by at least one pin.
   */
  pinned: number;
}
/**
 * A commit's answer: the entry, and whether the ref was cached already (the first commit wins).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisCommitted".
 */
export interface AnalysisCommitted {
  entry: AnalysisEntry;
  existed: boolean;
}
/**
 * One artifact in the host's analysis cache (`<server-data>/cache/analysis/`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisEntry".
 */
export interface AnalysisEntry {
  artifact: ArtifactRef;
  /**
   * The artifact file's size.
   */
  bytes: number;
  /**
   * BLAKE3 of the artifact file (lower-case hex).
   */
  contentBlake3: string;
  /**
   * Unix ms.
   */
  createdAt: number;
  /**
   * The input's duration the artifact was validated against.
   */
  durationMs: number;
  /**
   * The analyzed source's content fingerprint (the recipe's).
   */
  fingerprint: string;
  kind: ArtifactKind;
  /**
   * Unix ms: eviction is least recently used first.
   */
  lastUseAt: number;
  recipe: Recipe;
}
/**
 * Everything that can change an artifact's content (pl §8.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Recipe".
 */
export interface Recipe {
  input: RecipeInput;
  runtime: RuntimeClass;
  spec: RecipeSpec;
}
/**
 * Where the analyzed input came from on this machine.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RecipeInput".
 */
export interface RecipeInput {
  feed: FeedRef;
  /**
   * The source's content fingerprint.
   */
  fingerprint: string;
  /**
   * The content language the analysis is forced to, in its canonical BCP 47 spelling
   * ([`canonical_language`]); absent: the analyzer detects it. Left out of the canonical
   * JSON when absent, so an id made without one is the id made before this field existed
   * (8C Task 17-run, owner decision 2026-11-27).
   */
  language?: string;
  /**
   * The stream index within the source.
   */
  stream: number;
}
/**
 * The audio (or frame) feed the analyzer read: 6C's `pcm16m` key and stage versions
 * (media §7.2: stage version `<recipe>.<RENDER_VERSION>.<AUDIO_VERSION>`) and the decoder
 * class that produced the samples. Shared with `fin-plugin-api`'s host calls.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FeedRef".
 */
export interface FeedRef {
  audioVersion: number;
  decoderClass: string;
  recipe: string;
  recipeVersion: number;
  renderVersion: number;
}
/**
 * The inference runtime that ran the models.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RuntimeClass".
 */
export interface RuntimeClass {
  /**
   * The ONNX Runtime version loaded.
   */
  ort: string;
  provider: RuntimeProvider;
}
/**
 * The portable part of a recipe: no fingerprint, no runtime class. fc §3.3's effect ABI 2
 * `artifact` mode stores it as an item's input; each machine re-derives the full recipe.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RecipeSpec".
 */
export interface RecipeSpec {
  /**
   * The analyzer contribution's id.
   */
  analyzer: string;
  /**
   * The manifest's analyzer version (for `@finisher/speech`, `<semver>+s<SPEECH_VERSION>`).
   */
  analyzerVersion: string;
  /**
   * The models' SHA-256s (64 lower-case hex digits each); a set: the canonical form sorts it.
   */
  models: string[];
  /**
   * The resolved params, defaults included: an object of integers, strings, booleans,
   * arrays and objects (no floats).
   */
  params: unknown;
}
/**
 * `analysis.find` (reach-checked): the newest artifact of `kind` for the input whose recipe
 * matches this host's runtime class.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisFind".
 */
export interface AnalysisFind {
  fingerprint: string;
  kind: ArtifactKind;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisFindReply".
 */
export interface AnalysisFindReply {
  ref?: ArtifactRef;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisGcResult".
 */
export interface AnalysisGcResult {
  /**
   * What the cache holds after.
   */
  bytes: number;
  evicted: number;
  freedBytes: number;
}
/**
 * `analysis.get` (`project:read` or `media:read`, reach-checked). Inline pages are at most
 * the context's `pageBytes` before base64; page 0's reply carries `contentBlake3`, which every
 * later request sends as `expect` (a changed artifact is `ARTIFACT_STALE`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisGet".
 */
export interface AnalysisGet {
  /**
   * How `analysis.get` delivers an artifact.
   */
  delivery?: "file" | "inline";
  /**
   * Inline only: page 0's `contentBlake3`, for every later page.
   */
  expect?: string;
  /**
   * Inline only: the page (0 when absent).
   */
  page?: number;
  ref: ArtifactRef;
}
/**
 * `analysis.run`: one analysis answered, from a job or from the cache.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalysisRun".
 */
export interface AnalysisRun {
  analyzer: AnalyzerRef;
  /**
   * The committed artifact; only a succeeded run has it.
   */
  artifact?: IdRef;
  attempts: number;
  cacheHit: boolean;
  code?: Code;
  /**
   * The input's seconds as a log₂ bucket; only a succeeded run has it.
   */
  inputSecondsLog2?: number;
  /**
   * `LANGUAGES`.
   */
  language: Name;
  /**
   * The models the run used, in the order given (none for a cache hit).
   */
  models?: AnalysisModelRef[];
  outcome: JobOutcome;
  provider: AnalysisProvider;
  /**
   * Run seconds per input second, times 1000; only a succeeded run has it.
   */
  rtfMilli?: number;
}
/**
 * What the analyzer reads: the input and what the host knows of it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzeInput".
 */
export interface AnalyzeInput {
  /**
   * The input's duration in milliseconds: every time in the artifact is within it.
   */
  durationMs: number;
  /**
   * The source's content fingerprint (`media.pcm` takes it).
   */
  fingerprint: string;
  /**
   * The content language (BCP 47) the request or the project names; absent: detect.
   */
  language?: string;
}
/**
 * An `analyze` v1 job's result.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzeResult".
 */
export interface AnalyzeResult {
  artifacts: ArtifactOut[];
}
/**
 * One artifact the analyzer wrote.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArtifactOut".
 */
export interface ArtifactOut {
  /**
   * The file's size, as written through the SDK's declared-size writer.
   */
  bytes: number;
  /**
   * BLAKE3 of the file's bytes, 64 lower-case hex digits.
   */
  contentBlake3: string;
  /**
   * A plain name in this job's `out/` ([`output_name_ok`]); the host joins it itself.
   */
  file: string;
  kind: ArtifactKind;
}
/**
 * An `analyze` v1 job's params.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzeRun".
 */
export interface AnalyzeRun {
  /**
   * The analyzer contribution's id in the plugin's manifest.
   */
  analyzer: string;
  /**
   * The artifact this job makes (its recipe's id; the job's dedupe key).
   */
  artifact: ArtifactRef;
  input: AnalyzeInput;
  models: ModelPath[];
  /**
   * The resolved params, defaults included (the recipe's `spec.params`).
   */
  params: unknown;
  recipe: Recipe;
}
/**
 * One model the job may read: one directory per model, the graph and its external data side
 * by side under their manifest names (Decision 10), granted read-only as the handle
 * `model:<id>` (arch D46).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelPath".
 */
export interface ModelPath {
  /**
   * The file names under the handle `model:<id>`.
   */
  files: string[];
  /**
   * The manifest's model id.
   */
  id: string;
  /**
   * The model's (or file set's) SHA-256.
   */
  sha256: string;
}
/**
 * An analyzer: code a plugin runs in a cold `analyze` job over a media or project input to make
 * one artifact (a built-in kind such as a transcript, or a kind the pack defines), with its
 * parameters, resources and the models it needs declared up front.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzerContribution".
 */
export interface AnalyzerContribution {
  appliesTo: AppliesTo;
  /**
   * The kind of artifact it makes (one per job in 8C).
   */
  artifact: ArtifactKind;
  artifactSchema?: SchemaSubset;
  /**
   * The params' defaults: an object of values of `params` (its `required` aside). The host
   * merges a request over them (`resolveAnalyzerParams`) and hashes the resolved values.
   */
  defaults?: unknown;
  /**
   * `[a-z][a-z0-9-]{0,31}`, unique in the plugin.
   */
  id: string;
  inputs: AnalyzerInputs;
  /**
   * The version of that kind's format it writes (the transcript is kv 1). For a pack's kind,
   * the version of its `artifactSchema`: every analyzer of the manifest making the kind
   * declares the same.
   */
  kv: number;
  /**
   * Ids of the manifest's `models` this analyzer needs, each once.
   */
  models?: string[];
  params: SchemaSubset;
  resources: AnalyzerResources;
  /**
   * A library stage (`analyze:<plugin>:<analyzer>`), when it runs over library files.
   */
  stage?: StageDecl;
  /**
   * Semver, build metadata allowed (`@finisher/speech` writes `<semver>+s<SPEECH_VERSION>`);
   * part of every recipe, so a new version re-keys every artifact.
   */
  version: string;
}
/**
 * Which inputs an analyzer covers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AppliesTo".
 */
export interface AppliesTo {
  /**
   * Content languages (BCP 47). **Absent: any** language the analyzer reports; **empty:
   * none** (Decision 24: the bundled speech manifest lists no language until one passes
   * the gate).
   */
  languages?: string[];
  /**
   * At least one, each once.
   */
  media: MediaKind[];
}
/**
 * A command's argument schema: the JSON Schema subset of 8B Decision 13 (an object schema with `additionalProperties: false` at every object).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SchemaSubset".
 */
export interface SchemaSubset {
  [k: string]: unknown;
}
/**
 * What one job of the analyzer needs.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AnalyzerResources".
 */
export interface AnalyzerResources {
  /**
   * 1 to 16,384 MiB: the job's memory limit.
   */
  memoryMiB: number;
  /**
   * 1 to 64: intra-op threads it uses.
   */
  threads: number;
}
/**
 * A library stage for the analyzer (5D; Decision 21).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StageDecl".
 */
export interface StageDecl {
  /**
   * Whether attached libraries run it unless a person turns it off.
   */
  default?: boolean;
  /**
   * Stages that must be done for a file first (`pcm16m` for audio).
   */
  dependsOn?: string[];
  /**
   * Always `true` in 8C (the only stage kind).
   */
  library: boolean;
}
/**
 * The process run began (the journal opened with a purpose on, or one turned on). Platform
 * facts only (Decision 5): no host, user, IP, serial or hardware model.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionStart".
 */
export interface SessionStart {
  app: Version;
  arch: Arch;
  /**
   * Logical cores.
   */
  cores: number;
  /**
   * Memory rounded to a power-of-two GiB.
   */
  memGiB: number;
  os: OsFamily;
  osMajor: number;
  profile: BuildProfile;
  /**
   * `@finisher/contracts` `PROTOCOL_VERSION`.
   */
  protocol: number;
}
/**
 * The run ended cleanly.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionEnd".
 */
export interface SessionEnd {
  uptimeS: number;
}
/**
 * A start found the previous run still open in `state.json`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionUnclean".
 */
export interface SessionUnclean {
  previous: IdRef;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ConsentChanged".
 */
export interface ConsentChanged {
  basis: Basis;
  from: Purposes;
  /**
   * The new consent revision.
   */
  rev: number;
  to: Purposes;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JournalDropped".
 */
export interface JournalDropped {
  /**
   * The dropped entries' `approx_bytes`.
   */
  bytes: number;
  count: number;
  /**
   * The start of the counting window (ms since the epoch).
   */
  since: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LogCommit".
 */
export interface LogCommit {
  /**
   * The request's `baseRev` (edits only).
   */
  baseRev?: number;
  code?: Code;
  /**
   * Conflict code → count, from `CONFLICT`'s `details.conflicts`.
   */
  conflicts?: {
    [k: string]: number;
  };
  /**
   * Training only: the intent as committed, or as requested on failure.
   */
  intent?: TxIntent;
  intentOmitted?: IntentOmitted;
  /**
   * The txIds this record names (an undo's undone units, a merge's copies, a pick's or
   * revert's target, a recovery's records).
   */
  links?: IdRef[];
  micros: number;
  /**
   * Op kind → count (`OP_KINDS`).
   */
  ops?: {
    [k: string]: number;
  };
  outcome: CommitOutcome;
  /**
   * Committed `baseRev` − request `baseRev`, when `rebased`.
   */
  rebasedOver?: number;
  record: CommitRecord;
}
/**
 * One transaction of an intent. Built only by [`IntentTx::from_tx`] (or decoded, which
 * refuses a raw `asset.add` or `asset.update` path); its fields are read through accessors.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "IntentTx".
 */
export interface IntentTx {
  argsHash?: Hashed;
  author: Hashed;
  baseRev: number;
  branch?: BranchId;
  /**
   * The ops, each `asset.add` and `asset.update` `location.path` a keyed path token
   * ([`PathRef::token`]).
   */
  ops: Op[];
  schemaVersion: number;
  /**
   * The rev the write's author last read (`Tx.seenRev`, arch D41), as stamped.
   */
  seenRev?: number;
  /**
   * The undo stack a rollback's record acts on (`Tx.stack`, arch D44), keyed as an author
   * is. A non-person author's stack (an agent session's `agent:<role>:<session>`) hashes
   * as that author does; the owner's stack hashes as its name, `owner`.
   */
  stack?: Hashed;
  txId: IdRef;
}
/**
 * `asset.add`: what probing found, by kind (plan 4C Task 7). Each kind carries its own
 * fields and none of the others': `media` a positive `duration` and its `video`/`audio`
 * streams; `image` and `svg` an `image`; `lottieTemplate` a positive `duration` and `lottie`;
 * `font` a `font` (with its whole-file SHA-256); `lut` a `lut`. The file is named by
 * `location`, `fingerprint` and, when hashed at probe, `contentHash` (schema 9, arch D40).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetAdd".
 */
export interface AssetAdd {
  audio?: AudioInfo;
  bin?: string;
  /**
   * The whole file's BLAKE3, `blake3:` and 64 lowercase hex.
   */
  contentHash?: string;
  duration?: Rational;
  /**
   * From a client `fp2:` or `blake3:` and 64 lowercase hex; `fp1:` from replay and
   * internal applies only.
   */
  fingerprint: string;
  font?: FontFile;
  id: string;
  image?: ImageInfo;
  /**
   * `media` when absent: a sub-project 4B (schema 1) `asset.add` names no kind.
   */
  kind?: "media" | "image" | "svg" | "lottieTemplate" | "font" | "lut" | "matte";
  location: AssetLocation;
  lottie?: LottieInfo;
  lut?: LutInfo;
  video?: VideoInfo;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioInfo".
 */
export interface AudioInfo {
  channels: number;
  sampleRate: number;
}
/**
 * An imported font file (plan 4C Decision 37): its whole-file SHA-256, size, format and faces.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFile".
 */
export interface FontFile {
  faces: FontFace[];
  format: FontFormat;
  sha256: string;
  size: number;
}
/**
 * One face of a font file, as `fin_text::font_info` reads it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFace".
 */
export interface FontFace {
  family: string;
  index: number;
  italic: boolean;
  /**
   * ISO 15924 script codes the face covers.
   */
  scripts: string[];
  weight: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ImageInfo".
 */
export interface ImageInfo {
  height: number;
  width: number;
}
/**
 * An asset file's location: `path` below `root`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetLocation".
 */
export interface AssetLocation {
  /**
   * Relative to the root: `/`-separated, as given (no Unicode normalisation). For a
   * `legacy` root, schema 8's `path` string verbatim (absolute or relative).
   */
  path: string;
  root: AssetRoot;
}
/**
 * A dotLottie template: its canvas, timing, replaceable slots and the font families it names.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LottieInfo".
 */
export interface LottieInfo {
  duration: Rational;
  fonts?: string[];
  height: number;
  rate: Rational;
  slots?: SlotSpec[];
  width: number;
}
/**
 * One replaceable slot of a template: its id and value kind (as the template declares it).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SlotSpec".
 */
export interface SlotSpec {
  id: string;
  kind: string;
}
/**
 * A `.cube` LUT: its edge size.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LutInfo".
 */
export interface LutInfo {
  size: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VideoInfo".
 */
export interface VideoInfo {
  display?: DisplaySize;
  /**
   * The coded height, in px.
   */
  height: number;
  pixelAspect?: Rational;
  rate: Rational;
  rotation?: Rotation;
  /**
   * The coded width, in px.
   */
  width: number;
}
/**
 * A picture's display size in px (`VideoInfo.display`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DisplaySize".
 */
export interface DisplaySize {
  height: number;
  width: number;
}
/**
 * The transcript artifact a caption came from, and its word range (`[first, end)`).
 *
 * `artifact` is a plain `String` (pl §3.9: the serialised model does not change) holding an
 * [`crate::analysis::ArtifactRef`]'s text, `ar:<kind>:<hex16>` (`ar:transcript:` and 16
 * lower-case hex digits of the recipe's BLAKE3). It is not parsed on read: values written
 * before 8C (free strings) load unchanged; code that resolves it parses it with
 * `ArtifactRef::parse`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionSource".
 */
export interface CaptionSource {
  artifact: string;
  /**
   * @minItems 2
   * @maxItems 2
   */
  wordRange: [number, number];
}
/**
 * One word; `start` and `end` are relative to the item's start (plan 4C Decision 13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Word".
 */
export interface Word {
  end: Rational;
  start: Rational;
  text: string;
}
/**
 * `item.trim`: moves one edge of `item` by `delta` seconds (positive moves it later).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemTrim".
 */
export interface ItemTrim {
  /**
   * Internal (every trim's inverse): this item alone, not its link group (plan 4C
   * Decision 19). A `strict` trim is always alone.
   */
  alone?: boolean;
  delta: Rational;
  edge: Edge;
  item: string;
  mode: TrimMode;
}
/**
 * `item.delete`: takes `item` off its track.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemDelete".
 */
export interface ItemDelete {
  item: string;
  mode: DeleteMode;
}
/**
 * `item.slip`: moves the source of `item` (a clip or nested item) under it by `delta`
 * source seconds (`sourceIn += delta`); its place on the timeline and its item-relative times
 * stay. The source range is policy.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemSlip".
 */
export interface ItemSlip {
  delta: Rational;
  item: string;
}
/**
 * `item.split`: cuts `item` at `offset` (item-relative seconds, strictly inside it). The left
 * part keeps the id and ends at `offset`; the right part is a copy (effects keep their ids,
 * item-relative times move by `−offset`, no link group) named by `id`, a `$name` placeholder.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemSplit".
 */
export interface ItemSplit {
  id: string;
  item: string;
  offset: Rational;
}
/**
 * `item.move`: moves `item` to `track` at `at` (a position in the frame before the op, plan
 * 4C Decision 15), and every member of its link group by the same time on its own track
 * (only the named item changes track). `ripple` closes the gap it leaves and opens room at
 * the target on each track; `overwrite` lifts it and carves the target range.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemMove".
 */
export interface ItemMove {
  at: Rational;
  item: string;
  mode: InsertMode;
  track: string;
}
/**
 * `item.slide`: moves `item` (alone) by `delta` seconds on its track, trimming the
 * neighbour touching each side so nothing else moves: the one before it at its end, the one
 * after it at its start. A side with no touching neighbour needs room in the gap
 * (`SLIDE_BLOCKED`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemSlide".
 */
export interface ItemSlide {
  delta: Rational;
  item: string;
  sides?: SlideSides;
}
/**
 * The neighbours an internal `item.slide` trims; a side without one trims nothing there.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SlideSides".
 */
export interface SlideSides {
  after?: string;
  before?: string;
}
/**
 * `item.link`: makes `items` (at least two, on one timeline, none linked yet) one link group
 * named `id` (a `$name` placeholder). Internal applies (inverses) may name a literal id: a new
 * group (the inverse of `item.unlink`, one member included), or an existing one the items
 * join (the undo of a removal that left a member alone, 4C Tasks 9–10 review).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemLink".
 */
export interface ItemLink {
  id: string;
  items: string[];
}
/**
 * `item.unlink`: dissolves link group `group` (internal, with `items`: only those members
 * leave it).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemUnlink".
 */
export interface ItemUnlink {
  group: string;
  items?: string[];
}
/**
 * `transition.set`: the transition at the cut between `between[0]` (outgoing) and
 * `between[1]` (incoming), touching items of `track`, centred on the cut. `id` is a `$name`
 * placeholder to create one, or the literal id of the one to update (a literal id naming no
 * transition restores it: internal only). `kind` and `params` as the transition's (schema 9,
 * arch D47): an update sets them whole.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TransitionSet".
 */
export interface TransitionSet {
  /**
   * @minItems 2
   * @maxItems 2
   */
  between: [string, string];
  curve?: Curve;
  duration: Rational;
  id: string;
  kind: TransitionKindName;
  params?: {
    [k: string]: ParamValue;
  };
  track: string;
}
/**
 * `transition.remove`: takes transition `transition` off its track.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TransitionRemove".
 */
export interface TransitionRemove {
  transition: string;
}
/**
 * `track.add`: a new empty track of `kind` on `timeline`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackAdd".
 */
export interface TrackAdd {
  id: string;
  index?: number;
  kind: TrackKind;
  name?: string;
  timeline: string;
}
/**
 * `track.remove`: takes `track` off its timeline, with its items when `withItems`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackRemove".
 */
export interface TrackRemove {
  track: string;
  withItems?: boolean;
}
/**
 * `track.move`: puts `track` at `index` of its timeline's tracks.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackMove".
 */
export interface TrackMove {
  index: number;
  track: string;
}
/**
 * `track.set`: sets `path` of `track` to `value`; no `value` resets it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackSet".
 */
export interface TrackSet {
  path: string;
  track: string;
  value?: ParamValue;
}
/**
 * `timeline.add`: a new empty timeline.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TimelineAdd".
 */
export interface TimelineAdd {
  id: string;
  name: string;
  rate: Rational;
  resolution: Resolution;
}
/**
 * Frame size in pixels.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Resolution".
 */
export interface Resolution {
  height: number;
  width: number;
}
/**
 * `timeline.set`: sets `path` of `timeline` to `value`; no `value` resets it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TimelineSet".
 */
export interface TimelineSet {
  path: string;
  timeline: string;
  value?: ParamValue;
}
/**
 * `timeline.remove`: takes `timeline` off the project with its tracks, items and markers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TimelineRemove".
 */
export interface TimelineRemove {
  timeline: string;
}
/**
 * `marker.add`: a marker on `timeline` at `at`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MarkerAdd".
 */
export interface MarkerAdd {
  at: Rational;
  color?: string;
  duration?: Rational;
  id: string;
  label: string;
  timeline: string;
}
/**
 * `marker.set`: sets `path` of `marker` to `value`; no `value` clears it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MarkerSet".
 */
export interface MarkerSet {
  marker: string;
  path: string;
  value?: ParamValue;
}
/**
 * `marker.remove`: takes `marker` off its timeline.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MarkerRemove".
 */
export interface MarkerRemove {
  marker: string;
}
/**
 * `bin.add`: a bin named `name`, inside `parent` when given.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BinAdd".
 */
export interface BinAdd {
  id: string;
  name: string;
  parent?: string;
}
/**
 * `bin.move`: puts `bin` inside `parent` (at the top when absent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BinMove".
 */
export interface BinMove {
  bin: string;
  parent?: string;
}
/**
 * `bin.remove`: takes the empty `bin` off the project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BinRemove".
 */
export interface BinRemove {
  bin: string;
}
/**
 * `asset.move`: puts `asset` in `bin` (at the top when absent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetMove".
 */
export interface AssetMove {
  asset: string;
  bin?: string;
}
/**
 * `asset.reprobe`: `asset`'s streams are now `video` and `audio`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetReprobe".
 */
export interface AssetReprobe {
  asset: string;
  audio?: AudioInfo;
  video?: VideoInfo;
}
/**
 * `asset.update`: asset `id` now points at `location` with what probing it found.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetUpdate".
 */
export interface AssetUpdate {
  audio?: AudioInfo;
  /**
   * The new file's whole BLAKE3, `blake3:` and 64 lowercase hex; absent clears it.
   */
  contentHash?: string;
  duration?: Rational;
  /**
   * As `asset.add`'s: from a client `fp2:` or `blake3:`, `fp1:` from internal applies.
   */
  fingerprint: string;
  font?: FontFile;
  id: string;
  image?: ImageInfo;
  /**
   * What the new file probed as; it must be the asset's kind (`kindChanged`).
   */
  kind: AssetKind;
  location: AssetLocation;
  lottie?: LottieInfo;
  lut?: LutInfo;
  /**
   * Internal (an inverse's): the font pins to put back as they were, by key.
   */
  pins?: {
    [k: string]: FontPin;
  };
  video?: VideoInfo;
}
/**
 * One face of one exact file: `face` is the index inside a collection (0 for a single font).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontPin".
 */
export interface FontPin {
  face: number;
  family: string;
  format: FontFormat;
  italic: boolean;
  /**
   * ISO 15924 script codes the face covers (as `fin_text::font_info` reports them).
   */
  scripts: string[];
  /**
   * The whole file's SHA-256, 64 lowercase hex digits.
   */
  sha256: string;
  /**
   * The file's size in bytes.
   */
  size: number;
  source: FontSource;
  weight: number;
}
/**
 * `asset.hash`: asset `id`, whose fingerprint is `fingerprint`, has the whole-file hash
 * `contentHash`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetHash".
 */
export interface AssetHash {
  /**
   * `blake3:` and 64 lowercase hex; absent only in an inverse (the asset had none).
   */
  contentHash?: string;
  /**
   * The asset's fingerprint the hash was computed for (`ASSET_CHANGED` otherwise).
   */
  fingerprint: string;
  id: string;
}
/**
 * `track.restore` (internal): puts `track` back on `timeline` at `index`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackRestore".
 */
export interface TrackRestore {
  index: number;
  timeline: string;
  track: Track;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Track".
 */
export interface Track {
  /**
   * Decibels.
   */
  gain?: number;
  id: string;
  /**
   * Sorted by `start`, non-overlapping.
   */
  items: Item[];
  kind: TrackKind;
  lock?: boolean;
  mute?: boolean;
  name: string;
  solo?: boolean;
  transitions?: Transition[];
}
/**
 * The item's own audio: gain in dB, pan in −1…1, fades in seconds. A fade's offset
 * (schema 4) places its window past the item's edge: the fade-in runs over
 * `[start − fadeInOffset, start − fadeInOffset + fadeIn)`, the fade-out over
 * `[end + fadeOutOffset − fadeOut, end + fadeOutOffset)`, and only the part inside the item
 * sounds. A split sets them so each half keeps the original envelope (spec §5.13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioParams".
 */
export interface AudioParams {
  fadeIn?: Rational;
  fadeInOffset?: Rational;
  fadeOut?: Rational;
  fadeOutOffset?: Rational;
  gain?: number;
  pan?: number;
}
/**
 * Fractions of the item's size cut from each side.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Crop".
 */
export interface Crop {
  bottom?: number;
  left?: number;
  right?: number;
  top?: number;
}
/**
 * One effect of an item (`fx<n>`, addressed as `(item, effect)`); `params` is sparse.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Effect".
 */
export interface Effect {
  enabled?: boolean;
  id: string;
  kind: string;
  params?: {
    [k: string]: ParamValue;
  };
}
/**
 * A keyframe; `at` is relative to the item's start (plan 4C Decision 13). `id` (`kf<n>`) is
 * stable (spec §5.12): unique within the item, kept by trims, moves and splits.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Keyframe".
 */
export interface Keyframe {
  at: Rational;
  id: string;
  interp: Interp;
  value: ParamValue;
}
/**
 * A matte that masks the item (the legacy slot: the item's first mask, mode `intersect`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Mask".
 */
export interface Mask {
  choke?: number;
  feather?: number;
  invert?: boolean;
  /**
   * A `matte` asset id (schema 7). An older free string that names no asset stays as it is
   * and renders `MATTE_MISSING` until relinked (plan 6D Decision 2).
   */
  matte: string;
}
/**
 * One mask of an item's list (`mk<n>`, unique per item; a split copies it with its id).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskEntry".
 */
export interface MaskEntry {
  /**
   * Timeline px, −1000…1000: positive shrinks the edge.
   */
  choke?: number;
  enabled?: boolean;
  /**
   * Timeline px, at least 0.
   */
  feather?: number;
  id: string;
  invert?: boolean;
  mode?: MaskMode;
  source: MaskSource;
}
/**
 * A shape mask (module docs); `rotation` and `radius` are omitted at 0.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ShapeMask".
 */
export interface ShapeMask {
  /**
   * Item-normalised.
   *
   * @minItems 2
   * @maxItems 2
   */
  center: [number, number];
  /**
   * A rectangle's corner radius, 0…1 of the shorter half-side.
   */
  radius?: number;
  /**
   * Degrees, clockwise.
   */
  rotation?: number;
  shape: ShapeKind;
  /**
   * Item-normalised.
   *
   * @minItems 2
   * @maxItems 2
   */
  size: [number, number];
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Transform".
 */
export interface Transform {
  /**
   * Item-normalised.
   *
   * @minItems 2
   * @maxItems 2
   */
  anchor?: [number, number];
  /**
   * Pixels from the frame centre.
   *
   * @minItems 2
   * @maxItems 2
   */
  position?: [number, number];
  /**
   * Degrees.
   */
  rotation?: number;
  /**
   * @minItems 2
   * @maxItems 2
   */
  scale?: [number, number];
}
/**
 * A transition at the cut between two touching items of one track, centred on the cut.
 * Schema 9 (arch D47, #314): `kind` is a kind name ([`TransitionKindName`]: a built-in, a
 * pack's qualified kind, or a later release's bare one) and `params` its sparse parameter
 * values, omitted when empty (policy-only until 8H; structurally at most
 * [`MAX_TRANSITION_PARAMS_STRUCTURAL`](crate::model::MAX_TRANSITION_PARAMS_STRUCTURAL)). No
 * keyframes: a
 * transition's only time axis is its `progress`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Transition".
 */
export interface Transition {
  /**
   * The outgoing item, then the incoming one.
   *
   * @minItems 2
   * @maxItems 2
   */
  between: [string, string];
  curve?: Curve;
  duration: Rational;
  id: string;
  kind: TransitionKindName;
  params?: {
    [k: string]: ParamValue;
  };
}
/**
 * `timeline.restore` (internal): puts `timeline` back at `index` of the project's timelines.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TimelineRestore".
 */
export interface TimelineRestore {
  index: number;
  timeline: Timeline;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Timeline".
 */
export interface Timeline {
  id: string;
  /**
   * Sorted by `at`. Markers never ripple.
   */
  markers?: Marker[];
  name: string;
  rate: Rational;
  resolution: Resolution;
  /**
   * Compositing order, bottom first.
   */
  tracks: Track[];
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Marker".
 */
export interface Marker {
  at: Rational;
  color?: string;
  duration?: Rational;
  id: string;
  label: string;
}
/**
 * `item.remove` (internal): takes item `id` off its track.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemRemove".
 */
export interface ItemRemove {
  id: string;
  mode: DeleteMode;
}
/**
 * `item.restore` (internal): puts `item` back on `track` at its `start`. Its id may be a
 * `$placeholder` (spec §4.3): the item then gets a newly allocated id.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemRestore".
 */
export interface ItemRestore {
  item: Item;
  mode: DeleteMode;
  track: string;
}
/**
 * `param.set`: sets `path` of `item` to `value`; no `value` resets it to its default.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ParamSet".
 */
export interface ParamSet {
  item: string;
  path: string;
  value?: ParamValue;
}
/**
 * `effect.add`: an effect of `kind` on `item` at index `at` (appended when absent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectAdd".
 */
export interface EffectAdd {
  at?: number;
  id: string;
  item: string;
  kind: string;
  params?: {
    [k: string]: ParamValue;
  };
}
/**
 * `effect.remove`: takes `effect` off `item`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectRemove".
 */
export interface EffectRemove {
  effect: string;
  item: string;
}
/**
 * `effect.move`: `effect` of `item` to index `to`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectMove".
 */
export interface EffectMove {
  effect: string;
  item: string;
  to: number;
}
/**
 * `keyframe.set`: the key `key` (or, in the client time form, the key at `at`) of `path` of
 * `item`, at `at` (default: where it is) with `value` and `interp`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyframeSet".
 */
export interface KeyframeSet {
  at?: Rational;
  interp: Interp;
  item: string;
  /**
   * A key id (`kf<n>`), or a `$name` placeholder for a new key.
   */
  key?: string;
  path: string;
  value: ParamValue;
}
/**
 * `keyframe.remove`: the key `key` (or, in the client time form, the key at `at`) of `path`
 * of `item`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyframeRemove".
 */
export interface KeyframeRemove {
  at?: Rational;
  item: string;
  key?: string;
  path: string;
}
/**
 * `keyframe.restore` (internal): key `key` of `path` of `item` back at `at`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyframeRestore".
 */
export interface KeyframeRestore {
  at: Rational;
  interp: Interp;
  item: string;
  key: string;
  path: string;
  value: ParamValue;
}
/**
 * `effect.restore` (internal): `effect` back on `item` at `index`, with its `keyframes`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectRestore".
 */
export interface EffectRestore {
  effect: Effect;
  index: number;
  item: string;
  keyframes?: {
    [k: string]: Keyframe[];
  };
}
/**
 * `style.add`: a project style named `name`, from `from`, with `set` applied, then the copied
 * `safeArea` and the `origin`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StyleAdd".
 */
export interface StyleAdd {
  from?: string;
  id: string;
  name: string;
  origin?: string;
  safeArea?: SafeArea;
  set?: {
    [k: string]: ParamValue;
  };
}
/**
 * A safe zone copied into a style (schema 10, arch D48, #316): insets from each edge in px at
 * the reference size `width × height`, scaled to the timeline by axis as a named zone is
 * (`captions::area_box`). `zone` is the catalogue name it was copied from, provenance only.
 *
 * Structural bounds ([`SafeArea::check`], shared by `style.add`, `style.setSafeArea` and a
 * pack's style file): `width`, `height` 1 to [`MAX_SAFE_AREA_PX`], each inset at most that,
 * `left + right < width`, `top + bottom < height`, `zone` at most
 * [`MAX_SAFE_AREA_ZONE_BYTES`] bytes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SafeArea".
 */
export interface SafeArea {
  bottom: number;
  height: number;
  left: number;
  right: number;
  top: number;
  width: number;
  zone?: string;
}
/**
 * `style.set`: sets `path` of `style` to `value`; no `value` resets it to the default
 * style's (or removes an optional part).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StyleSet".
 */
export interface StyleSet {
  path: string;
  style: string;
  value?: ParamValue;
}
/**
 * `style.remove`: takes `style` off the project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StyleRemove".
 */
export interface StyleRemove {
  style: string;
}
/**
 * `style.setSafeArea`: `style` takes `area`; no `area` clears it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StyleSetSafeArea".
 */
export interface StyleSetSafeArea {
  area?: SafeArea;
  style: string;
}
/**
 * `font.pin`: pins `key` to `pin`, at `fallback` in the fallback order if given.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontPinOp".
 */
export interface FontPinOp {
  fallback?: number;
  key: string;
  pin: FontPin;
}
/**
 * `font.unpin`: drops pin `key`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontUnpin".
 */
export interface FontUnpin {
  /**
   * Internal: drop only the key's fallback place.
   */
  fallbackOnly?: boolean;
  key: string;
}
/**
 * `font.repin`: pins `key` to `pin` instead.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontRepin".
 */
export interface FontRepin {
  key: string;
  pin: FontPin;
}
/**
 * `caption.setText`: `item`'s words become `text`'s.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionSetText".
 */
export interface CaptionSetText {
  item: string;
  text: string;
}
/**
 * `caption.setWords`: `item`'s words become `words`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionSetWords".
 */
export interface CaptionSetWords {
  item: string;
  /**
   * The caption's source (none: no source).
   */
  source?: CaptionSource;
  words: Word[];
}
/**
 * `caption.split`: cuts `item` before word `word`; the right part is `id`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionSplit".
 */
export interface CaptionSplit {
  id: string;
  item: string;
  word: number;
}
/**
 * `caption.merge`: `item` takes in `with`, the next caption on its track.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionMerge".
 */
export interface CaptionMerge {
  item: string;
  /**
   * Internal, written only by the record step from schema 12 (a client may not send it):
   * the merge keeps one side's source, as a merge stored before schema 13 did. Absent when
   * false.
   */
  keepSource?: boolean;
  with: string;
}
/**
 * `caption.setStyle`: `item` takes `style`; `overrides`, when given, replace its overrides.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionSetStyle".
 */
export interface CaptionSetStyle {
  item: string;
  overrides?: {
    [k: string]: ParamValue;
  };
  style: string;
}
/**
 * `mask.set`: `mask` on `item`, replacing any mask it had.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskSet".
 */
export interface MaskSet {
  item: string;
  keyframes?: {
    [k: string]: Keyframe[];
  };
  mask: Mask;
}
/**
 * `mask.remove`: takes the mask of `item` off.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskRemove".
 */
export interface MaskRemove {
  item: string;
}
/**
 * `track.closeRange`: removes `[from, to)` from `track`, closing the gap (module docs).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackCloseRange".
 */
export interface TrackCloseRange {
  from: Rational;
  to: Rational;
  track: string;
}
/**
 * `track.openRange`: opens `duration` seconds of empty time on `track` at `at`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrackOpenRange".
 */
export interface TrackOpenRange {
  at: Rational;
  duration: Rational;
  track: string;
}
/**
 * `mask.add`: `mask` on `item` as entry `id`, at index `at` (appended when absent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskAdd".
 */
export interface MaskAdd {
  at?: number;
  id: string;
  item: string;
  keyframes?: {
    [k: string]: Keyframe[];
  };
  mask: MaskSpec;
}
/**
 * A mask as `mask.add` gives it: an entry without its id.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskSpec".
 */
export interface MaskSpec {
  choke?: number;
  enabled?: boolean;
  feather?: number;
  invert?: boolean;
  mode?: MaskMode;
  source: MaskSource;
}
/**
 * `mask.update`: entry `mask` of `item` reads `source`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskUpdate".
 */
export interface MaskUpdate {
  item: string;
  keyframes?: {
    [k: string]: Keyframe[];
  };
  mask: string;
  source: MaskSource;
}
/**
 * `mask.move`: entry `mask` of `item` to index `to`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskMove".
 */
export interface MaskMove {
  item: string;
  mask: string;
  to: number;
}
/**
 * `mask.drop`: entry `mask` off `item`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskDrop".
 */
export interface MaskDrop {
  item: string;
  mask: string;
}
/**
 * `item.relink`: points `item` (a clip or an image item) at `asset`, another asset of the
 * kind it shows; its id, place, source range, effects and keyframes stay. The source range
 * fitting the new asset is policy.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemRelink".
 */
export interface ItemRelink {
  asset: string;
  item: string;
}
/**
 * `project.setContentLanguage`: the project's content language is `language`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectSetContentLanguage".
 */
export interface ProjectSetContentLanguage {
  /**
   * A BCP 47 tag in canonical case (`en`, `pt-BR`); absent returns the project to unset.
   */
  language?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CliCommand".
 */
export interface CliCommand {
  argsHash?: Hashed;
  code?: Code;
  dryRun: boolean;
  exit: number;
  /**
   * The flag names parsed, sorted (`CLI_FLAGS`).
   */
  flags?: Name[];
  micros: number;
  name: Name;
  online: boolean;
  txIds?: IdRef[];
}
/**
 * `rpc.stats`: one non-stream RPC method (`RPC_METHODS`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RpcStats".
 */
export interface RpcStats {
  histogram: Histogram;
  key: Name;
}
/**
 * One window's timings for one key. `buckets[i]` counts the samples with
 * `2^i ≤ micros < 2^(i+1)` (`buckets[0]` also counts 0, the last bucket everything above);
 * trailing empty buckets are omitted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Histogram".
 */
export interface Histogram {
  buckets: number[];
  count: number;
  /**
   * Error code → count.
   */
  errors?: {
    [k: string]: number;
  };
  maxMicros: number;
  /**
   * The window's start (ms since the epoch) and length.
   */
  start: number;
  windowMs: number;
}
/**
 * `eval.stats`: one of `fin-node`'s eval calls (`EVAL_KEYS`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EvalStats".
 */
export interface EvalStats {
  histogram: Histogram;
  key: Name;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontsFetch".
 */
export interface FontsFetch {
  bundled: boolean;
  bytes: number;
  code?: Code;
  entry: Hashed;
  micros: number;
  outcome: FetchOutcome;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StorageState".
 */
export interface StorageState {
  reason: Code;
  state: StorageMode;
}
/**
 * `plugin.lifecycle`: one plugin call (plan, install, update, downgrade, remove, enable,
 * disable, revoke).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginLifecycle".
 */
export interface PluginLifecycle {
  /**
   * From `PLUGIN_ACTIONS`.
   */
  action: Name;
  /**
   * The package's unpacked bytes as a log₂ bucket ([`log2_bucket`]).
   */
  bytesLog2: number;
  code?: Code;
  kind: PluginKindName;
  micros: number;
  outcome: PluginOutcome;
  /**
   * Permissions added or widened against the installed version (all of them for a first
   * install), capped at 255.
   */
  permissionsAdded: number;
  plugin?: PluginRef;
  risk: RiskName;
  source: PluginSourceName;
}
/**
 * `registry.refresh`: one refresh of a registry's trusted metadata.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RegistryRefresh".
 */
export interface RegistryRefresh {
  /**
   * A human principal asked for it (agents' and `system`'s refreshes install nothing).
   */
  byHuman: boolean;
  /**
   * A `TUF_*` code, `CLOCK_SUSPECT`, `REGISTRY_UNREACHABLE`, ...
   */
  code?: Code;
  micros: number;
  outcome: PluginOutcome;
  /**
   * Roles whose trusted version changed.
   */
  rolesUpdated: number;
  /**
   * Days the registry's metadata is past its expiry (relaxed freshness), when it is.
   */
  staleDays?: number;
  /**
   * Targets listed after the refresh, as a log₂ bucket.
   */
  targetsLog2: number;
}
/**
 * `plugin.stats`: one plugin's host traffic over one window (a minute), sent when the
 * plugin did anything in it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginStats".
 */
export interface PluginStats {
  /**
   * Its jobs that ended `PLUGIN_CRASHED`.
   */
  crashes: number;
  egress?: PluginEgressStats;
  /**
   * Per method family (`PLUGIN_METHOD_FAMILIES`), each at most once.
   */
  families?: PluginMethodStats[];
  /**
   * `log` calls dropped by the rate limit.
   */
  logDropped: number;
  plugin: PluginRef;
  /**
   * stderr lines dropped by the byte limit.
   */
  stderrDropped: number;
  /**
   * Its jobs that ended `PLUGIN_TIMEOUT`.
   */
  timeouts: number;
  /**
   * The window's length in seconds.
   */
  windowS: number;
}
/**
 * The egress broker's counts for one plugin in a `plugin.stats` window (Task 8's counters,
 * differenced per window). Refusals by reason; no origin, URL or body.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginEgressStats".
 */
export interface PluginEgressStats {
  bytesInLog2: number;
  bytesOutLog2: number;
  completed: number;
  /**
   * `EGRESS_DENIED`: an origin it was not granted.
   */
  denied: number;
  failed: number;
  notHttps: number;
  privateAddress: number;
  rateLimited: number;
  redirectsFollowed: number;
  redirectsReturned: number;
  requests: number;
  secretMissing: number;
  timeouts: number;
  tooLarge: number;
}
/**
 * One method family's calls in a `plugin.stats` window.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginMethodStats".
 */
export interface PluginMethodStats {
  /**
   * Params bytes over the window, as a log₂ bucket.
   */
  bytesInLog2: number;
  /**
   * Reply bytes over the window, as a log₂ bucket.
   */
  bytesOutLog2: number;
  calls: number;
  /**
   * Error code → count.
   */
  errors?: {
    [k: string]: number;
  };
  family: Name;
  p50Micros: number;
  p95Micros: number;
  /**
   * Calls refused for reach (`PROJECT_NOT_FOUND`, `BRANCH_NOT_ALLOWED`, a library).
   */
  reachDenials: number;
}
/**
 * `plugin.exit`: a plugin process ended (built from the same exit as its `worker.exit`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginExit".
 */
export interface PluginExit {
  exitCode?: number;
  jobsServed: number;
  plugin: PluginRef;
  reason: PluginExitReason;
  signal?: Name;
  uptimeS: number;
}
/**
 * `plugin.command`: one run of a plugin command (`plugin.command.run`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginCommand".
 */
export interface PluginCommand {
  /**
   * Training only: the arguments as validated.
   */
  args?: Body;
  argsOmitted?: ArgsOmitted;
  code?: Code;
  command: Hashed;
  dryRun?: boolean;
  micros: number;
  /**
   * Op kind → count of the ops it returned (`OP_KINDS`).
   */
  ops?: {
    [k: string]: number;
  };
  outcome: PluginCommandOutcome;
  plugin: PluginRef;
  txId?: IdRef;
}
/**
 * `plugin.file`: one run of a plugin file command (`plugin.file.run`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileEvent".
 */
export interface PluginFileEvent {
  /**
   * Input bytes as a log₂ bucket (`log2_bucket`; import and publish).
   */
  bytesInLog2?: number;
  /**
   * Total exported bytes as a log₂ bucket (`log2_bucket`; export).
   */
  bytesOutLog2?: number;
  code?: Code;
  command: Hashed;
  direction: PluginFileDirection;
  dryRun?: boolean;
  /**
   * Number of files placed by an export.
   */
  filesOut?: number;
  micros: number;
  outcome: PluginFileOutcome;
  plugin: PluginRef;
  txId?: IdRef;
}
/**
 * `plugin.ui`: one render of a plugin surface (`ui.render`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiEvent".
 */
export interface PluginUiEvent {
  code?: Code;
  micros: number;
  outcome: PluginUiOutcome;
  plugin: PluginRef;
  surface: Hashed;
}
/**
 * `model.fetch`: one model fetch (a download, or a request for a placed model).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelFetch".
 */
export interface ModelFetch {
  /**
   * The model's bytes as a log₂ bucket.
   */
  bytesLog2: number;
  code?: Code;
  micros: number;
  model: AnalysisModelRef;
  outcome: ModelFetchOutcome;
  /**
   * A file continued from an earlier attempt's `part.json`.
   */
  resumed: boolean;
}
/**
 * An `INTERNAL` error, or one of the store's unexpected codes, returned through `fin-node`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ErrorInternal".
 */
export interface ErrorInternal {
  call: Name;
  code: Code;
  /**
   * The keys of the error's `details` (`DETAIL_KEYS`), never their values.
   */
  details?: Name[];
}
/**
 * A panic or an uncaught error. Under diagnostics, metadata only: the repo-relative
 * location (or none, with `thirdParty`), the keyed hash of the scrubbed message (so the same
 * crash groups without its text) and the thread. The scrubbed message itself is content.
 * No backtrace frames.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ErrorPanic".
 */
export interface ErrorPanic {
  location?: SrcLoc;
  message?: Scrubbed;
  messageHash: Hashed;
  thirdParty: boolean;
  thread: PanicThread;
  where: PanicWhere;
}
/**
 * `job.done` (`kv` 2: `kv` 1 plus the optional `media` object of sub-project 6).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobDone".
 */
export interface JobDone {
  attempts: number;
  code?: Code;
  family: Name;
  /**
   * The helper processes started over all attempts.
   */
  helpers: number;
  /**
   * Whether isolation (bisection) ran.
   */
  isolated: boolean;
  /**
   * Batch kinds: the job's item count.
   */
  items?: number;
  /**
   * Batch kinds: the items that failed.
   */
  itemsFailed?: number;
  kind: Name;
  media?: JobMedia;
  outcome: JobOutcome;
  priority: JobPriority;
  /**
   * From submit to the first start.
   */
  queuedMs: number;
  /**
   * The sum of every attempt's run time.
   */
  runMicros: number;
  warm: boolean;
}
/**
 * The `media` object of `job.done` `kv` 2: what a media job did. `codec`, `backend` and `hw`
 * describe the decode that served the job (the first source it decoded; `none` when it
 * decoded nothing). Kinds (6B-1 Task 19): `media.look`; `media.proxy` (frames encoded, the
 * proxy's size; its encoder is in `encoder` and in `render.stats`' `encode` rows);
 * `media.thumbs` (thumbnails or sprites made, from the proxy or the original it decoded);
 * `media.probeDeep` (its first frame); `media.render` (6E Task 16: an export's first source
 * decoded, its video encoder in `encoder`, the template's frame, `N` frames, and the output's
 * seconds over the whole job's wall seconds).
 * The audio kinds (6C plan Task 22: `media.pcm`, `media.waveform`, `media.listen`) name the
 * audio codec they decoded, with `hw` false, `resolution` `sd` and `frames` samples ÷ 1,024.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobMedia".
 */
export interface JobMedia {
  backend: Name;
  /**
   * Every source the job needed was already open in the warm worker (and it needed one).
   */
  cacheHit: boolean;
  codec: Name;
  copyPath: CopyPath;
  /**
   * The encode that made the job's output (owner answer 6, 2026-11-14; spec 6 §26.7):
   * `media.proxy`'s and `media.render`'s video encoder. Absent for the kinds that encode
   * nothing and on entries written before the field (additive, no `kv` bump).
   */
  encoder?: JobEncoder;
  /**
   * Frames the job produced.
   */
  frames: number;
  hw: boolean;
  /**
   * The largest frame the job produced.
   */
  resolution: ResolutionBucket;
  /**
   * Media seconds produced per wall second of rendering, in thousandths (1000 = real
   * time): the frames' durations at the timeline's rate over decode + composite +
   * readback time (`media.proxy`: the frames' durations at the source's nominal rate over the
   * decode, scale and encode time). `0` when the job took no measurable time, and for kinds
   * that do not play media through (`media.thumbs`, `media.probeDeep`).
   */
  rtFactorMilli: number;
}
/**
 * `job.done.media.encoder`: the encoder's codec, backend and whether it ran on hardware.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobEncoder".
 */
export interface JobEncoder {
  backend: Name;
  codec: Name;
  hw: boolean;
}
/**
 * `worker.exit` (`kv` 2: `plugin` is a [`PluginRef`], Decision 22 of sp8b; `kv` 1 had a
 * `Hashed` that nothing ever filled).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkerExit".
 */
export interface WorkerExit {
  exitCode?: number;
  family: Name;
  helperKind?: ProcessHelperKind;
  jobsServed: number;
  lifetimeS: number;
  plugin?: PluginRef;
  reason: ExitReason;
  role: ProcessRole;
  sandboxed: boolean;
  signal?: Name;
}
/**
 * `library.scan` (`kv` 1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryScan".
 */
export interface LibraryScan {
  added: number;
  changed: number;
  code?: Code;
  /**
   * The catalog's live directories after the scan, as a log₂ bucket.
   */
  dirs: number;
  /**
   * The catalog's live files after the scan, as a log₂ bucket.
   */
  files: number;
  /**
   * A full scan (else a poll, a targeted scan or a watch rescan).
   */
  full: boolean;
  micros: number;
  missing: number;
  /**
   * Rows that kept their history under a new path (renames by file id).
   */
  moved: number;
  outcome: JobOutcome;
  /**
   * Catalogued cloud-only files and directories after the scan.
   */
  placeholders: number;
  storage: LibraryStorageName;
  trigger: ScanTrigger;
}
/**
 * `sandbox.unconfined` (`kv` 1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxUnconfined".
 */
export interface SandboxUnconfined {
  os: SandboxOs;
  profile: SandboxProfileName;
  reason: UnconfinedReason;
}
/**
 * `auth.pair` (`kv` 1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AuthPair".
 */
export interface AuthPair {
  /**
   * From the redeem to the owner's answer (`approved`, `rejected`).
   */
  micros?: number;
  outcome: PairOutcome;
  /**
   * The device's platform, once a device redeemed the offer.
   */
  platform?: PairPlatform;
  /**
   * How the device reached the server, once it redeemed.
   */
  route?: PairRoute;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiAction".
 */
export interface UiAction {}
/**
 * `review.verdict`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReviewVerdict".
 */
export interface ReviewVerdict {
  /**
   * Counts of the transactions accepted and rejected by the decision.
   */
  accepted: number;
  by: VerdictBy;
  itemKind: ReviewItemKind;
  /**
   * Seconds since the item opened (or since the transaction, for the tracker's entries).
   */
  openS: number;
  /**
   * Training only: the reason the person gave.
   */
  reason?: Scrubbed;
  rejected: number;
  sessionId?: IdRef;
  /**
   * @maxItems 64
   */
  txIds: IdRef[];
  verdict: Verdict;
  via?: VerdictVia;
}
/**
 * `media.capabilities` (`kv` 4, 6B-1 plan Decision 19; 6D; 6C: audio profile rows): once per server run, what the media
 * worker can decode and encode per codec, profile and bit depth (with the guidance codes of
 * every gap), its audio rows, the encoders that passed their test clip with their session
 * limits and adapters, the GPU it draws on (with how it was chosen and whether it was pinned)
 * and the sandbox it runs in. `kv` 1 (6A) and 2 (6B-1, no choice or pin) are gone, as
 * `job.done` 1 went: no upcaster.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaCapabilitiesEvent".
 */
export interface MediaCapabilitiesEvent {
  audio: AudioCodecEntry[];
  codecs: CodecEntry[];
  copyPath: CopyPath;
  encoders: EncoderEntry[];
  gpu?: GpuEntry;
  /**
   * `RENDER_VERSION`: part of every cache key.
   */
  renderVersion: number;
  sandbox: Sandbox;
}
/**
 * One audio codec (and profile, for HE-AAC) on this machine.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioCodecEntry".
 */
export interface AudioCodecEntry {
  backends: BackendEntry[];
  codec: Name;
  decode: SupportClass;
  encode: SupportClass;
  guidance?: GuidanceEntry[];
  /**
   * The profile the row is about (`MEDIA_PROFILES`: `heAac`); absent, the codec as a whole.
   */
  profile?: Name;
}
/**
 * A backend, who provides it (spec §6.1's vendor class), which way it serves the row and
 * whether it runs on hardware.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BackendEntry".
 */
export interface BackendEntry {
  class: BackendClass;
  direction: CodecDirection;
  hw: boolean;
  name: Name;
}
/**
 * One gap of a row, by code.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GuidanceEntry".
 */
export interface GuidanceEntry {
  batch?: GuidanceBatch;
  code: GapCode;
}
/**
 * One video codec (and profile and bit depth, when the row is about one) on this machine.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecEntry".
 */
export interface CodecEntry {
  /**
   * The backends that would serve it, decode first, in the order they are tried.
   */
  backends: BackendEntry[];
  bitDepth?: number;
  codec: Name;
  decode: SupportClass;
  encode: SupportClass;
  guidance?: GuidanceEntry[];
  profile?: Name;
}
/**
 * An encoder that encoded the capability probe's test clip (6B-1 plan Decision 19).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EncoderEntry".
 */
export interface EncoderEntry {
  adapter?: AdapterIds;
  backend: Name;
  class: BackendClass;
  codec: Name;
  hw: boolean;
  /**
   * Intra-only frames per second at 540p on the test clip.
   */
  intraFps?: number;
  intraOnly: boolean;
  /**
   * Concurrent sessions that opened, up to 4.
   */
  sessionLimit?: number;
}
/**
 * The GPU adapter frames are composited on: numeric ids only (owner decision 7). The
 * adapter's and driver's name strings identify hardware and are never recorded.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GpuEntry".
 */
export interface GpuEntry {
  adapterType: AdapterType;
  /**
   * The adapters the compositor enumerated: the backend sets it read until one had a GPU,
   * or the pinned adapter's backend at the last attempt.
   */
  adaptersSeen: number;
  backend: Name;
  /**
   * The PCI device id.
   */
  deviceId: number;
  /**
   * The driver's major version, when its version string has one.
   */
  driverMajor?: number;
  /**
   * Why this adapter was chosen.
   */
  pick: AdapterPick;
  pinSource: AdapterPinSource;
  /**
   * Whether the adapter was opened by its identity (its `pinSource` is not `none`).
   */
  pinned: boolean;
  /**
   * A CPU adapter (lavapipe, WARP).
   */
  software: boolean;
  /**
   * The PCI vendor id.
   */
  vendorId: number;
}
/**
 * `render.stats` (`kv` 1): per-minute histograms of render stages in micros, one entry per
 * phase and backend. `backend` is the decode backend for `decode`, the GPU API for
 * `composite` and `readback`, and the encoder for `encode` (6B-1: proxies). A worker sends what it measured since its last job ended, so
 * several entries may share a window (`histogram.start`): readers add them.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderStats".
 */
export interface RenderStats {
  backend: Name;
  histogram: Histogram;
  phase: RenderPhase;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreviewStats".
 */
export interface PreviewStats {}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderSample".
 */
export interface RenderSample {}
/**
 * The result of applying a transaction to a project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Applied".
 */
export interface Applied {
  /**
   * Placeholder (`$name`) to allocated id.
   */
  bindings: {
    [k: string]: string;
  };
  diff: Diff;
  inverse: Op[];
  project: Project;
}
/**
 * What a transaction changed, op by op: each entry names the op that recorded it (`op`),
 * and both lists are in op order. An op may record any number of changes and shifts.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Diff".
 */
export interface Diff {
  changes: Change[];
  shifts: Shift[];
}
/**
 * One entity an op changed (plan 4C Decision 4). `op`: the index of the op in its transaction
 * that made the change. The optional fields are omitted on the wire when absent (never
 * `null`):
 * - `track`: for an item, the track it is on (after the op; for a removed item, the track it
 *   was taken off), so a footprint and replay's track check see the tracks of ops that record
 *   no shift (a lift, a strict or overwrite trim, a roll, a slip, a split); none for assets;
 * - `edge`: the edge an `updated` change moved, if that is all it did to the entity;
 * - `path`: the parameter an `updated` change set (a registry path), if that is all it did;
 * - `by`: the content offset of a start-edge move: every item-relative time of the entity
 *   moved by it (plan 4C Decision 13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Change".
 */
export interface Change {
  by?: Rational;
  change: ChangeKind;
  edge?: Edge;
  id: string;
  kind: EntityKind;
  op: number;
  path?: string;
  timeline?: string;
  track?: string;
}
/**
 * Items on `track` at or after `from` moved by `by` (ripple), recorded by op `op` of the
 * transaction.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Shift".
 */
export interface Shift {
  by: Rational;
  from: Rational;
  op: number;
  track: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Project".
 */
export interface Project {
  assets: {
    [k: string]: Asset;
  };
  bins?: {
    [k: string]: Bin;
  };
  /**
   * The language of the project's speech and captions (not of the interface), a canonical
   * BCP 47 tag; absent while none is set (schema 15, `project.setContentLanguage`).
   */
  contentLanguage?: string;
  fonts?: Fonts;
  id: string;
  name: string;
  rate: Rational;
  schemaVersion: number;
  styles?: {
    [k: string]: CaptionStyle;
  };
  /**
   * The first is the main timeline.
   */
  timelines: Timeline[];
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Asset".
 */
export interface Asset {
  audio?: AudioInfo;
  bin?: string;
  /**
   * The whole file's BLAKE3, `blake3:` and 64 lowercase hex, once hashed (schema 9).
   */
  contentHash?: string;
  duration?: Rational;
  /**
   * What the file is: `fp2:` and 64 hex (the sampled fingerprint), `blake3:` and 64 hex
   * (the whole-file hash, after a sampled collision), or `fp1:` (a `legacy` asset). Cache
   * keys and artifact ids name it.
   */
  fingerprint: string;
  font?: FontFile;
  id: string;
  image?: ImageInfo;
  kind: AssetKind;
  location: AssetLocation;
  lottie?: LottieInfo;
  lut?: LutInfo;
  video?: VideoInfo;
}
/**
 * A folder of assets; `parent` nests it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Bin".
 */
export interface Bin {
  id: string;
  name: string;
  parent?: string;
}
/**
 * The pins, keyed by [`font_key`], and the fallback order (pin keys, first tried first).
 * Empty until a caption edit pins a face; omitted from the project JSON while empty.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Fonts".
 */
export interface Fonts {
  fallback?: string[];
  pins?: {
    [k: string]: FontPin;
  };
}
/**
 * A caption style: a built-in preset (`preset:<name>`, its frozen v1 values in
 * `fin_core::captions::frozen_v1`) or a project style (`st<n>`, made by `style.add`). Lengths
 * are px at the timeline resolution.
 *
 * - `text` names the face (**family, weight, italic**: it resolves to a font pin, Decision
 *   29) and how lines are set;
 * - `stroke`, `background` and `highlight` (the spoken word's colour) are optional;
 * - `position` places the block inside its safe zone: `safeArea` when the style has one (a
 *   copied zone, arch D48, #316), else the v1 zone `safeZone` names (read from
 *   `fin_core::captions::frozen_v1::zones`);
 * - `maxChars` (per line), `maxLines`, `gap` (a pause at least this long starts a new block;
 *   0 never does) and `maxDuration` are the block-splitting rule (`captions::blocks`);
 * - `animation` (schema 7) is the words' animation preset; absent is `none`;
 * - `origin` (schema 10) is provenance only: the built-in (`preset:<name>`) or pack style
 *   (`@publisher/pack:<name>`) the style was copied from. Eval, replay and validation never
 *   read it, and an edit keeps it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionStyle".
 */
export interface CaptionStyle {
  animation?: CaptionAnimation;
  background?: CaptionBox;
  color: string;
  gap: Rational;
  highlight?: string;
  id: string;
  maxChars: number;
  maxDuration?: Rational;
  maxLines: number;
  name: string;
  origin?: string;
  position: CaptionPosition;
  safeArea?: SafeArea;
  safeZone: string;
  stroke?: Stroke;
  text: TextStyle;
}
/**
 * A box behind the block. One equal to the default (transparent, no padding) is no box.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionBox".
 */
export interface CaptionBox {
  color: string;
  padding: number;
  radius: number;
}
/**
 * Where the block sits in its safe zone: against the zone's top, middle or bottom, moved
 * towards the middle by `offset` (a fraction of the zone's height, 0 to 1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionPosition".
 */
export interface CaptionPosition {
  anchor: Anchor;
  offset: number;
}
/**
 * An outline around the glyphs. A stroke equal to the default (width 0) is no stroke.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Stroke".
 */
export interface Stroke {
  color: string;
  width: number;
}
/**
 * The style a text is measured with.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TextStyle".
 */
export interface TextStyle {
  align: Align;
  family: string;
  italic: boolean;
  /**
   * Extra advance between shaping clusters (a base with its combining marks, or a
   * ligature), in em (a multiple of `size`; may be negative); none after a line's last.
   */
  letterSpacing: number;
  /**
   * Line advance as a multiple of `size` (e.g. 1.2).
   */
  lineHeight: number;
  /**
   * Font size in px.
   */
  size: number;
  weight: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArchiveMember".
 */
export interface ArchiveMember {
  format: ArchiveFormat;
  /**
   * The member's path inside the archive.
   */
  member: string;
}
/**
 * One argument that does not match: `path` is a JSON pointer into the arguments, `reason`
 * the failing keyword (`type`, `required`, `additionalProperties`, `enum`, `const`,
 * `minimum`, `maximum`, `minLength`, `maxLength`, `pattern`, `minItems`, `maxItems`), or
 * `schema` when the schema itself is outside the subset.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArgProblem".
 */
export interface ArgProblem {
  message: string;
  path: string;
  reason: string;
}
/**
 * A pending argument of one of the plugin's commands, named by a JSON pointer into its `args`
 * schema (the plan's open point: nested arguments bind too).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ArgTarget".
 */
export interface ArgTarget {
  command: string;
  pointer: string;
}
/**
 * An asset input (pl §10.4 point 3): names one of the entry's `assetRef` parameters, whose
 * asset is bound as `texture_2d<f32>` after the static textures.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AssetInput".
 */
export interface AssetInput {
  /**
   * The `assetRef` parameter's name; the WGSL binding is `asset_<i>`, by declaration order.
   */
  name: string;
}
/**
 * `attach`: a helper's job, its files only, and its directories.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Attach".
 */
export interface Attach {
  dirs: Dirs;
  files?: FileGrant[];
  job: string;
}
/**
 * The job directory and the process's private temp directory.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Dirs".
 */
export interface Dirs {
  job: string;
  tmp: string;
}
/**
 * One mapped file (or directory, `name` ending in `/`) of the job directory.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileGrant".
 */
export interface FileGrant {
  /**
   * The size 5C created it at; absent for a file written by `prepare` and for directories.
   */
  bytes?: number;
  mode: FileMode;
  name: string;
  path: string;
}
/**
 * One audio backend: its name (a `MEDIA_BACKENDS` entry, Decision 24), its class and what it
 * can decode and encode at most on the platforms it is built for.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioBackendEntry".
 */
export interface AudioBackendEntry {
  class: VendorClass;
  decode: AudioCodec[];
  /**
   * The profiles beyond the base one it also decodes (of the codecs in `decode`); every
   * encoder encodes the base profile only.
   */
  decodeProfiles: AudioProfile[];
  encode: AudioCodec[];
  name: string;
}
/**
 * One audio codec (and profile, when the row is about one: HE-AAC) on this machine: the
 * build's audio backends (6C) that serve it, with guidance for a gap (6C Tasks 15–17).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioCodecCaps".
 */
export interface AudioCodecCaps {
  backends: CapBackend[];
  codec: AudioCodec;
  decode: CapLevel;
  encode: CapLevel;
  guidance?: Guidance[];
  /**
   * Absent: the codec as a whole (AAC: AAC-LC).
   */
  profile?: AudioProfile;
}
/**
 * A backend that serves a codec row, by its `fin_media::backend` name.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CapBackend".
 */
export interface CapBackend {
  class: VendorClass;
  direction: Direction;
  /**
   * Runs on hardware (a hardware MFT, VideoToolbox's hardware decoder).
   */
  hw: boolean;
  name: string;
}
/**
 * One line of guidance for a gap: what to do about it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Guidance".
 */
export interface Guidance {
  batch?: Batch;
  code: GuidanceCode;
  /**
   * The direction the gap is about (absent: both), so a refusal of one direction passes on
   * its own lines only (6E: an export's encode refusal never shows a decode gap).
   */
  direction?: Direction;
  fix: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioCodecFact".
 */
export interface AudioCodecFact {
  codec: AudioCodec;
}
/**
 * One effect of an audio item: `numbers` cover the item's span without gaps, in order:
 * `[from, to)`, or `[preRoll.from, to)` when the item has a pre-roll, with the pieces of the
 * item's whole evaluation (the first may start before that span and the last end after it);
 * `values` are the params that do not move (enums, bools, text).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioEffectPlan".
 */
export interface AudioEffectPlan {
  id: string;
  kind: string;
  numbers?: {
    [k: string]: ParamSegment[];
  };
  values?: {
    [k: string]: PlanValue;
  };
}
/**
 * A number over `[from, to)`, read like a gain segment: the value at progress `x` of the
 * segment is `lerp(v[0], v[1], ease(lerp(u[0], u[1], x)))`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ParamSegment".
 */
export interface ParamSegment {
  from: Rational;
  interp: Interp;
  to: Rational;
  /**
   * @minItems 2
   * @maxItems 2
   */
  u: [number, number];
  /**
   * @minItems 2
   * @maxItems 2
   */
  v: [number, number];
}
/**
 * One item's part of the range: it plays `asset` from `sourceFrom` at `speed` over the
 * timeline span `[from, to)`. `gain` and `pan` cover that span without gaps, in order, with
 * the pieces of the item's whole evaluation: where the range clips the item, the first may
 * start before `from` and the last end after `to` (read them only within the span). An
 * item of a nested timeline lists the nested items it sounds through in `via`, outermost
 * first (its `item` and `track` are its own, on the nested timeline). `effects` are its
 * enabled effects with their numbers as segments over `[from, to)`, or over
 * `[preRoll.from, to)` when the item has a pre-roll, uncut by that span like `gain` and
 * `pan` (#567).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioItem".
 */
export interface AudioItem {
  asset: string;
  /**
   * The item's enabled audio effects in its order (plan 6C Decision 15); absent when none,
   * so plans without effects hash as before.
   */
  effects?: AudioEffectPlan[];
  from: Rational;
  gain: GainSegment[];
  item: string;
  pan: PanSegment[];
  /**
   * Where the item really starts, and where the mixer starts its effects and stretch, when
   * the range clips its start (audit RENDER-3, sub-project 6 spec §8.2); absent otherwise,
   * so plans of unclipped items hash as before. `effects` then cover `[preRoll.from, to)`.
   */
  preRoll?: PreRoll;
  sourceFrom: Rational;
  speed: Rational;
  to: Rational;
  track: string;
  via?: string[];
}
/**
 * Gain over `[from, to)` in dB: `db` are the end values of the keyframe span the segment
 * lies in, `u` the segment's progress range through that span, so the dB at progress `x` of
 * the segment is `lerp(db[0], db[1], ease(lerp(u[0], u[1], x)))` with `ease` from `interp`
 * (`hold`: `db[0]` throughout), plus each of the `add` terms at `x`. The `shapes` multiply
 * the amplitude.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GainSegment".
 */
export interface GainSegment {
  /**
   * The keyframed gains of the nested items the segment sounds through, innermost first
   * (audit RENDER-1); absent when none, so other plans hash as before.
   */
  add?: CurveTerm[];
  /**
   * @minItems 2
   * @maxItems 2
   */
  db: [number, number];
  from: Rational;
  interp: Interp;
  shapes?: Shape[];
  to: Rational;
  /**
   * @minItems 2
   * @maxItems 2
   */
  u: [number, number];
}
/**
 * A curve added to a segment's own value, read like it over the same progress `x`:
 * `lerp(v[0], v[1], ease(lerp(u[0], u[1], x)))` with `ease` from `interp`. A nested item's
 * keyframed gain (dB) or pan over its contents: one `interp`/`u` cannot hold two eased curves,
 * so their sum is kept exact as terms.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CurveTerm".
 */
export interface CurveTerm {
  interp: Interp;
  /**
   * @minItems 2
   * @maxItems 2
   */
  u: [number, number];
  /**
   * @minItems 2
   * @maxItems 2
   */
  v: [number, number];
}
/**
 * A fade or crossfade side over a segment: `p` is its progress at the segment's ends (0 → 1
 * across the whole fade). Its amplitude factor is `curve(p)` for `fadeIn`/`crossIn` and
 * `curve(1 − p)` for `fadeOut`/`crossOut` (`linear`: `x`; `equalPower`: `sqrt(x)`-shaped, as
 * the mixer defines it).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Shape".
 */
export interface Shape {
  curve: Curve;
  kind: AudioShapeKind;
  /**
   * @minItems 2
   * @maxItems 2
   */
  p: [number, number];
}
/**
 * Pan over `[from, to)` (−1 left … 1 right; the mixer clamps the sum with the `add` terms),
 * read like [`GainSegment`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PanSegment".
 */
export interface PanSegment {
  /**
   * The keyframed pans of the nested items the segment sounds through, innermost first.
   */
  add?: CurveTerm[];
  from: Rational;
  interp: Interp;
  /**
   * @minItems 2
   * @maxItems 2
   */
  pan: [number, number];
  to: Rational;
  /**
   * @minItems 2
   * @maxItems 2
   */
  u: [number, number];
}
/**
 * Where an item the range clips really starts, and where its pre-roll does.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreRoll".
 */
export interface PreRoll {
  /**
   * Where the mixer starts the item's effects and stretch: `origin + k × 512/48000` for the
   * largest `k ≥ 0` that is at least 500 ms before the item's `from`, else `origin`.
   */
  from: Rational;
  /**
   * The item's first instant in the full evaluation, on this timeline.
   */
  origin: Rational;
  /**
   * The source time playing at `origin`.
   */
  sourceOrigin: Rational;
}
/**
 * The items sounding in `[from, to)` of one timeline, in track then time order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioPlan".
 */
export interface AudioPlan {
  from: Rational;
  items: AudioItem[];
  timeline: string;
  to: Rational;
}
/**
 * AAC-LC (32–320 kb/s) or Opus (6–510 kb/s), stereo at 48 kHz.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioSpec".
 */
export interface AudioSpec {
  bitrate: number;
  channels: number;
  codec: AudioCodec;
  rate: number;
}
/**
 * The first audio track.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "AudioTrackInfo".
 */
export interface AudioTrackInfo {
  channels: number;
  codec: AudioCodec;
  fourcc: string;
  /**
   * Samples to drop at the end.
   */
  padding: number;
  /**
   * Samples to drop at the start (encoder delay: edit-list media time, `roll`, Opus
   * pre-skip).
   */
  priming: number;
  sampleRate: number;
  /**
   * Samples of silence before the first presented one: an initial empty edit puts the
   * track's audio this late on the source's timeline (readiness audit MEDIAIO-1). The reader
   * pads it, so sample 0 of its output is at source time 0. 0 (not serialised) without one.
   */
  start?: number;
}
/**
 * The backends a media job must not open (6B-1 Task 8 review round 2): what the capability
 * report the host planned with left out (its `dropped` decoders and `excluded` encoders). The
 * kinds' `prepare` hands it to the worker as `start.job.extra.avoid`; the worker opens
 * decoders and encoders from the rest without probing again (a cold worker's probe costs about
 * 0.5 s and, under load, could answer otherwise). Absent or empty: the worker's full set (no
 * report yet).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BackendAvoid".
 */
export interface BackendAvoid {
  decoders?: BackendRef[];
  encoders?: BackendRef[];
}
/**
 * A backend, by its `fin_media::backend` name, for one codec.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BackendRef".
 */
export interface BackendRef {
  backend: string;
  codec: VideoCodec;
}
/**
 * A mark on an item, asset, track or rail entry, shown while `when` holds.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Badge".
 */
export interface Badge {
  icon?: string;
  id: string;
  label: string;
  on: BadgeTarget;
  when?: UiExpr;
}
/**
 * Complete base token maps for the built-in dark and light themes (never holding locked tokens).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BaseThemesTable".
 */
export interface BaseThemesTable {
  dark: {
    [k: string]: TokenValue;
  };
  light: {
    [k: string]: TokenValue;
  };
}
/**
 * This server's beat in the project (`beat` in spec 4 §4.9.3 "Status").
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BeatState".
 */
export interface BeatState {
  /**
   * Milliseconds since this server's last beat that passed (or the acquisition that started
   * its beat), by the lease's clock; `None` while it holds nothing.
   */
  ageServerMs?: number | null;
  /**
   * The last fencing check failed only because `.finisher/` could not be listed (the leases
   * stand).
   */
  check?: string | null;
}
/**
 * A file a worker opens, with what it looked like when it was bound.
 *
 * `path` may be absolute anywhere on the machine (a `legacy` asset's stored path) and the
 * directories above the file may be links: **by design** only the file itself is opened
 * no-follow and checked against these facts. The binding is the host's, written from the
 * project's own model, never from anything a worker or a client sent in the job; `--replay`
 * never trusts it (it binds from the job directory). The worker opens it through
 * `fin-library`'s no-follow opener, which refuses it once its size, mtime or file id changed
 * (`ORIGINALS_MISSING {reason: changed}`); `mtimeNs` and `fileId` are encoded as
 * `fin-library`'s `Expect` encodes them (a decimal string; standard base64).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BoundFile".
 */
export interface BoundFile {
  fileId?: string;
  mtimeNs: string;
  /**
   * Absolute.
   */
  path: string;
  size: number;
}
/**
 * The answer of [`Store::create_branch`](crate::Store::create_branch): the new branch and
 * its `branch` record on the parent. `dry_run`: planned and rolled back, nothing kept (a
 * retry of a committed create answers with that create, `dry_run` false). The new branch is
 * `branchInfo` on the wire (#571: `branch` names a branch by reference).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BranchCreated".
 */
export interface BranchCreated {
  branchInfo: BranchView;
  dryRun: boolean;
  record: CommittedTx;
}
/**
 * A branch as listings show it ([`Store::branches`](crate::Store::branches), `branch.list`):
 * `display` is the reference that names it (its name, or `<name>#<id>` for an archived
 * branch or the second holder of a duplicate name); `head` its head seq (its fork seq until
 * its first record). `created_by` (`author` on the wire, #571: `createdBy` is an agent
 * session's creator object) is the author of the record that made it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BranchView".
 */
export interface BranchView {
  author: string;
  display: string;
  forkSeq: number;
  head: number;
  id: string;
  name: string;
  parent?: string | null;
  state: BranchState;
}
/**
 * A transaction as persisted: with its revision, resolved bindings and diff.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommittedTx".
 */
export interface CommittedTx {
  bindings: {
    [k: string]: string;
  };
  diff: Diff;
  /**
   * The record's kind and links; omitted for an `edit`. Boxed: most txs are edits, and a
   * link would double the size of every `CommittedTx`.
   */
  link?: Link;
  /**
   * The oldest model schema that reads this value (arch D39, #637), as storage writes it:
   * absent when it equals `tx.schemaVersion`. A newer record is served as stored, with its
   * stored floor; any other is served at this version, with this version's floor. So a
   * client tells an additive step from a breaking one.
   */
  minSchemaVersion?: number;
  rev: number;
  tx: Tx;
}
/**
 * A record's position on a branch's log, `{seq, hash}`: a `branchSet`'s `at` and a
 * `merge`'s `sourceAt` (spec 4 §4.9.2, §4.9.4). Not `deny_unknown_fields`: records evolve
 * only by arch D39's floors, so a later additive member is read as an unknown key like any
 * other (counted by the tolerant read, ignored at this version), never refused.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LogPos".
 */
export interface LogPos {
  hash: string;
  seq: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Tx".
 */
export interface Tx {
  /**
   * What produced the tx, for a client that sends an idempotency key as `txId`:
   * `blake3:<64 hex>` of the command input (op kinds and canonical args, before they were
   * resolved against a snapshot). A retry rebuilds `ops` against a newer head (positions
   * move; the stored tx is rebased), so `ops` cannot tell a retry from another command;
   * this can. The store refuses a `txId` it holds with another `argsHash`
   * (`IDEM_KEY_REUSED`). Stored with the record, so every server that imported it checks.
   */
  argsHash?: string;
  author: string;
  baseRev: number;
  branch: string;
  ops: Op[];
  schemaVersion: number;
  /**
   * The rev the write's author last read on `branch` (arch D41, #303); `baseRev` stays the
   * head the tx was applied to. Stored as stamped. A write that carries it is to be judged
   * over `(min(seenRev, baseRev), head]` against other authors' records and never remapped
   * (until that judgment lands, nothing reads it). A rebase keeps it (the same write); a
   * record a history planner makes (undo, redo, rollback, merge, pick, revert) has none.
   * Absent: not written, so records keep their bytes.
   */
  seenRev?: number;
  /**
   * The undo stack an `undo` or `redo` record acts on (`agent:<role>:<session>`), only when
   * it differs from its author's own stack key: a rollback recorded as the person acting
   * (arch D44, #309). Only the server sets it. Absent: not written.
   */
  stack?: string;
  /**
   * Reserved for the identity seam (arch D44, D53): the person the record was written by, a
   * subject id (`fin_core::subject_id_ok`). Absent means the owner, before and after. The
   * open core never writes it.
   */
  subject?: string;
  txId: string;
  via?: Via;
}
/**
 * The plugin command a transaction came from: `plugin` is `<id>@<version>`. Only the host's
 * plugin host (`apps/finisherd/src/plugins/host/commands.ts`) writes it; any other `via` is
 * stripped. fin-core never validates it: to everything here it is unchecked data.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Via".
 */
export interface Via {
  command: string;
  plugin: string;
}
/**
 * Why a branch is read-only by its subtree, or by itself (`branches[].readOnly` in
 * `project.status`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BranchReadOnly".
 */
export interface BranchReadOnly {
  /**
   * `CHAIN_FORK` or `CONFLICT_COPY` (stage 2: also `REMOTE_OWNER`; stage 3: also the
   * branch's lease reason, `LEASE_HELD`, `LEASE_LOST` or `CATCHING_UP`, and `CATCHING_UP`
   * while it rests on a differing seed).
   */
  reason: ReadOnlyReason;
  /**
   * The branch whose fork or conflict copy caused it: this one or an ancestor (the branch
   * itself for `REMOTE_OWNER` and a lease reason; for a differing seed, the branch whose
   * seed differs: this one or an ancestor).
   */
  scope: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "BranchStatus".
 */
export interface BranchStatus {
  /**
   * The branch id.
   */
  branch: string;
  /**
   * The highest seq in the folder (0: none).
   */
  exportedThrough: number;
  /**
   * The parent's seq it forks at (0 for `main`).
   */
  forkSeq: number;
  head: number;
  /**
   * Its display name (`main` for `main`; a branch without an index row: its id).
   */
  name: string;
  /**
   * The parent's id (`None` for `main`).
   */
  parent?: string | null;
  /**
   * Read-only by its subtree (U2 stage 2: a fork or a conflict copy on it or an ancestor),
   * with the branch that caused it; absent when writable by subtree.
   */
  readOnly?: BranchReadOnly;
  /**
   * Bumped whenever an import takes records out of this branch's history (a rewind): the
   * generation's `n`. `rewinds` on the wire (#571: `generation` is the `{incarnation, n}` a
   * client reads a branch at).
   */
  rewinds: number;
  state: BranchState;
}
/**
 * The long call a status was answered during (`status()`'s `busy`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Busy".
 */
export interface Busy {
  operation: string;
  /**
   * Unix ms the call started.
   */
  sinceMs: number;
}
/**
 * What one `gc` (or eviction pass) did.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CacheGcResult".
 */
export interface CacheGcResult {
  /**
   * What the cache holds afterwards (above the target only when the rest is pinned).
   */
  bytes: number;
  evicted: number;
  freedBytes: number;
}
/**
 * `media.cache.status` (`fin cache status`): what the cache holds against its cap.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CacheStatus".
 */
export interface CacheStatus {
  byRecipe: {
    [k: string]: RecipeUsage;
  };
  /**
   * Every entry's files and `meta.json`.
   */
  bytes: number;
  /**
   * Eviction keeps `bytes` at or below this (Decision 12).
   */
  capBytes: number;
  entriesTotal: number;
  /**
   * Entries with at least one pin (never evicted).
   */
  pinnedTotal: number;
}
/**
 * One recipe's share of the cache.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RecipeUsage".
 */
export interface RecipeUsage {
  bytes: number;
  entriesTotal: number;
}
/**
 * The limits of this job's calls and results.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CallLimits".
 */
export interface CallLimits {
  /**
   * The largest envelope line, in bytes.
   */
  messageBytes: number;
  /**
   * The largest page of a paged reply, in bytes before base64.
   */
  pageBytes: number;
  /**
   * The job's timeout in seconds (a command's own, at most 60).
   */
  timeoutS: number;
}
/**
 * `media.capabilities` takes no params (v1 and v2 alike).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CapabilitiesParams".
 */
export interface CapabilitiesParams {}
/**
 * One entry of the closed capability list: its spec spelling and the pattern [`Capability::parse`]
 * accepts, for the TypeScript mirror.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CapabilityPattern".
 */
export interface CapabilityPattern {
  pattern: string;
  regex: string;
}
/**
 * What a caption is painted with: the text colour, the optional stroke, background box and
 * highlight (the spoken word's colour), and the layout's top-left in frame px.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionPaint".
 */
export interface CaptionPaint {
  background?: PaintBox;
  /**
   * sRGB `[r, g, b, a]` in 0…1.
   *
   * @minItems 4
   * @maxItems 4
   */
  color: [number, number, number, number];
  /**
   * @minItems 4
   * @maxItems 4
   */
  highlight?: [number, number, number, number];
  /**
   * The layout's top-left, px from the frame's top-left.
   *
   * @minItems 2
   * @maxItems 2
   */
  origin: [number, number];
  stroke?: PaintStroke;
}
/**
 * The box behind each line: its colour, its padding around the line's ink box and its corner
 * radius, in px.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PaintBox".
 */
export interface PaintBox {
  /**
   * @minItems 4
   * @maxItems 4
   */
  color: [number, number, number, number];
  padding: number;
  radius: number;
}
/**
 * The glyphs' outline: its colour and width in px (drawn under the fill).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PaintStroke".
 */
export interface PaintStroke {
  /**
   * @minItems 4
   * @maxItems 4
   */
  color: [number, number, number, number];
  width: number;
}
/**
 * A caption's words at the plan's time, its paint, and its layout when it was measured.
 * `layout` is `null` when it was not, and `unmeasured` says why (plan 4C Decision 36).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionPlan".
 */
export interface CaptionPlan {
  layout: TextLayout | null;
  /**
   * Colours from the effective style and the layout's origin (plan 6D Decision 19).
   */
  paint: CaptionPaint;
  style: string;
  unmeasured?: Unmeasured;
  /**
   * Every word, in order (indices match the layout's word boxes).
   */
  words: WordPlan[];
}
/**
 * A measured layout, all lengths in 1/64 px. `width` is the widest line's ink, `height` the
 * lines' total advance. `overflow` is set when a line's ink box reaches outside
 * `0..max_width` (on either side) or there are more lines than `max_lines`. `missing` lists the code points no face maps (ascending);
 * `faces` the sha256s whose glyphs the layout uses, in request order.
 *
 * A text with more lines than `max_lines` is laid out to `max_lines + 1` lines only: the
 * words after them are not laid out (each a zero box at `x` 0 on line `lines.len()`, one past
 * the last), and `width`, `height`, `missing` and `faces` are those of the lines laid out.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TextLayout".
 */
export interface TextLayout {
  faces: string[];
  height: number;
  lines: LineBox[];
  missing: number[];
  overflow: boolean;
  width: number;
  words: WordBox[];
}
/**
 * One line. `x` is the left edge of its ink box after alignment and `width` the box's width,
 * `top` its top; `baseline` is measured from the layout's top. `words` is the half-open range
 * of word indices on it.
 *
 * An ink box is the horizontal union of the line's (or word's) glyph outlines where they are
 * drawn: glyphs are placed by their advances, letter spacing and shaping offsets, and each
 * outline's extent (side bearings, overhangs and positioned marks included) is what counts,
 * so a box may start before the pen or end past the last advance. A glyph with no outline
 * (a bitmap or colour emoji) counts its advance; whitespace counts nothing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LineBox".
 */
export interface LineBox {
  baseline: number;
  endWord: number;
  firstWord: number;
  height: number;
  rtl: boolean;
  top: number;
  width: number;
  x: number;
}
/**
 * One word's ink box on its line (see [`LineBox`]; visual order is given by `x`). A word
 * that draws nothing has a zero-width box at its pen position.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WordBox".
 */
export interface WordBox {
  line: number;
  width: number;
  x: number;
}
/**
 * Why a caption has no layout, and the font keys concerned.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Unmeasured".
 */
export interface Unmeasured {
  keys: string[];
  reason: UnmeasuredReason;
}
/**
 * One word: item-relative times clamped to the item, whether it is spoken at the plan's
 * time (`start ≤ local < end`), and its animation state (plan 6D Decision 19): `scale` about
 * its box's centre, `offset` in frame px, `opacity`, and `color` (absent: the paint's colour,
 * or its highlight while the word is active). Each is left out at its default (1, `[0, 0]`,
 * 1, absent), so a caption without animation has none of them.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WordPlan".
 */
export interface WordPlan {
  active: boolean;
  /**
   * @minItems 4
   * @maxItems 4
   */
  color?: [number, number, number, number];
  end: Rational;
  /**
   * Offset in frame px (absent = [0, 0]).
   *
   * @minItems 2
   * @maxItems 2
   */
  offset?: [number, number];
  /**
   * Opacity, 0…1 (absent = 1).
   */
  opacity?: number;
  /**
   * Scale about the word's box centre (absent = 1).
   */
  scale?: number;
  start: Rational;
  text: string;
}
/**
 * A caption style: a JSON file (`fin_core::CaptionStyle`) in the package that
 * `fin style add --from @pub/pack:<name>` copies into a project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CaptionStyleContribution".
 */
export interface CaptionStyleContribution {
  /**
   * The package path of the style file.
   */
  file: string;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
   */
  name: string;
  /**
   * A message key in the `en` catalogue for the style's display name.
   */
  title?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CatalogEntry".
 */
export interface CatalogEntry {
  family: string;
  homepage: string;
  /**
   * `[a-z0-9-]`, unique in the catalog.
   */
  id: string;
  licence: Licence;
  /**
   * The ISO 15924 scripts the entry is offered for (a fallback is chosen by these); each
   * style's default face covers them.
   */
  scripts: string[];
  styles: CatalogStyle[];
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Licence".
 */
export interface Licence {
  /**
   * An SPDX id from the permissive allow list (`catalog/rules.json`).
   */
  spdx: string;
  /**
   * The licence text at a pinned commit or tag.
   */
  url: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CatalogStyle".
 */
export interface CatalogStyle {
  /**
   * The face a fallback or an entry-level pin uses (a collection holds several).
   */
  defaultFace?: number;
  file: CatalogFile;
  /**
   * `[a-z0-9-]`, unique in its entry (`regular`, `bold`).
   */
  id: string;
  italic: boolean;
  /**
   * Tried in order: the upstream first, then mirrors serving the same bytes.
   */
  sources: CatalogSource[];
  weight: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CatalogFile".
 */
export interface CatalogFile {
  /**
   * Every face, as `fin_text::font_info` reads it (`warm_cache` checks).
   */
  faces: CatalogFace[];
  format: FontFormat;
  /**
   * Lowercase hex SHA-256 of the whole file: its cache name and its pin.
   */
  sha256: string;
  /**
   * Bytes; a download must match it exactly.
   */
  size: number;
  /**
   * A variable font's `wght` axis. Only a variable file may serve several styles (one per
   * weight in the range; the request's weight drives the axis).
   */
  variable?: Variable;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CatalogFace".
 */
export interface CatalogFace {
  family: string;
  index: number;
  italic: boolean;
  /**
   * ISO 15924 coverage by `fin_text::font_info`'s rule, sorted.
   */
  scripts: string[];
  weight: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Variable".
 */
export interface Variable {
  /**
   * The `fvar` `wght` axis' `[min, max]` (`warm_cache` checks).
   *
   * @minItems 2
   * @maxItems 2
   */
  wght: [number, number];
}
/**
 * Where a file can be fetched. A plain source serves the file itself; an archive source
 * serves an archive (its own `sha256` and `size`) holding the file as `archive.member`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CatalogSource".
 */
export interface CatalogSource {
  archive?: ArchiveMember;
  sha256?: string;
  size?: number;
  url: string;
}
/**
 * Why an item was relocated: the committed record that last moved or removed `neighbour`,
 * and its author when the log knows it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Cause".
 */
export interface Cause {
  author?: string;
  change: NeighbourChange;
  neighbour: string;
  txId: string;
}
/**
 * One check's outcome.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Check".
 */
export interface Check {
  details: {
    [k: string]: unknown;
  };
  name: string;
  ok: boolean;
}
/**
 * A clip overlay: a strip, heat map, ticks, keyframe marks or a label on the clip body.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ClipOverlay".
 */
export interface ClipOverlay {
  artifact?: string;
  as: ClipAs;
  /**
   * `item:<kind>` or `effect:<kind>`.
   */
  for: string;
  id: string;
  label?: string;
  marks?: string;
  slot?: string;
  /**
   * Always `itemTime`.
   */
  space: string;
  when?: UiExpr;
}
/**
 * What one codec a backend decodes or encodes covers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecBackendCaps".
 */
export interface CodecBackendCaps {
  /**
   * Bits per sample, 1 to 16, at least one.
   */
  bitDepths: number[];
  /**
   * At least one.
   */
  chroma: CodecChroma[];
  /**
   * The codec, `[a-z][A-Za-z0-9]{0,31}` (`h264`, `vp9`, `proRes`, `opus`).
   */
  codec: string;
  /**
   * The codec's profiles it covers, as the codec names them; empty: every profile.
   */
  profiles?: string[];
}
/**
 * A codec backend: what it decodes, encodes and demuxes, how it ranks among backends that
 * can do the same, and its own licence. Templates ask for capabilities, never backends
 * (media §9.2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecBackendContribution".
 */
export interface CodecBackendContribution {
  /**
   * Whether its decoded frames are bit-exact (the conformance profile checks it at T3).
   */
  bitExact?: boolean;
  decode?: CodecBackendCaps[];
  /**
   * Containers it demuxes (`mp4`, `webm`), each `[a-z][a-z0-9]{0,15}`; needs `media:file`.
   */
  demux?: string[];
  encode?: CodecBackendCaps[];
  /**
   * `[a-z][a-z0-9-]{0,31}`, unique in the plugin.
   */
  id: string;
  /**
   * The backend's own SPDX expression, classed by its worst term: a copyleft or unknown one
   * needs the copyleft acknowledgement and a registry the owner added.
   */
  licence: string;
  /**
   * Higher first among backends with the same capability.
   */
  priority?: number;
  /**
   * Required when it decodes or demuxes.
   */
  seekCost?: SeekCost;
}
/**
 * One codec (and profile and bit depth, when the row is about one) on this machine.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecCaps".
 */
export interface CodecCaps {
  /**
   * The backends that would serve it, decode first, in the order they are tried.
   */
  backends: CapBackend[];
  bitDepth?: number;
  codec: VideoCodec;
  decode: CapLevel;
  encode: CapLevel;
  guidance?: Guidance[];
  profile?: Profile;
}
/**
 * What an opened media original holds (its shallow probe's `media`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CodecFact".
 */
export interface CodecFact {
  asset: string;
  audio?: AudioCodecFact;
  container: ContainerKind;
  video?: VideoCodecFact;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VideoCodecFact".
 */
export interface VideoCodecFact {
  codec: VideoCodec;
  profile?: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ColourTags".
 */
export interface ColourTags {
  matrix: Matrix;
  primaries: Primaries;
  range: Range;
  siting: ChromaSiting;
  transfer: Transfer;
}
/**
 * A command's old name (#550): the registry's alias shape, no dates. A deny or ask written for
 * it holds whatever its state; a remembered allow of it lifts only while it is `live`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandAlias".
 */
export interface CommandAlias {
  /**
   * The command grammar, owned by no other name or alias of the plugin.
   */
  name: string;
  state: CommandAliasState;
}
/**
 * One of the plugin's own commands, with arguments bound by name.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandCall".
 */
export interface CommandCall {
  args?: {
    [k: string]: Bind;
  };
  name: string;
}
/**
 * What a person's editor shows when a command runs (arch D50's `ClientContext`): ids only,
 * never names or paths; times are the model's rationals, in timeline time. Unknown fields are
 * dropped (arch D39). The plugin reads it as context; it never names the command's target,
 * which its arguments do.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandClientContext".
 */
export interface CommandClientContext {
  /**
   * The branch id the ids were read on.
   */
  branch?: string;
  playhead?: string;
  /**
   * The revision the ids were read at.
   */
  rev?: number;
  selection?: CommandClientSelected[];
  timeline?: string;
  visible?: CommandClientVisible;
}
/**
 * One selected entity.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandClientSelected".
 */
export interface CommandClientSelected {
  id: string;
  kind: CommandClientSelectedKind;
}
/**
 * The visible range of the timeline.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandClientVisible".
 */
export interface CommandClientVisible {
  from: string;
  to: string;
}
/**
 * A plugin command: runs as `plugin:<id>/<name>` through a `plugin.command` job, takes
 * arguments checked against its `args` schema, and may return a transaction.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandContribution".
 */
export interface CommandContribution {
  /**
   * Old names of the command (#550), at most 16 live ones (#727); host feature `field:commands[].aliases`.
   */
  aliases?: CommandAlias[];
  args: SchemaSubset;
  /**
   * Where the command is listed (`[agent, ui]`, default both; fc §5.15). Listing only, never
   * authority. Host feature `field:commands[].audience`.
   */
  audience?: CommandAudience[];
  /**
   * Palette and menu category from the host's closed command categories table (fc §3.8). Host
   * feature `field:commands[].category`.
   */
  category?: string;
  /**
   * Icon name from the host's closed icon table (fc §3.8). Host feature
   * `field:commands[].icon`.
   */
  icon?: string;
  /**
   * Selection context a client may bind to arguments by name (`none` or `selection`; fc §3.8).
   * Defaults to `none`. Host feature `field:commands[].input`.
   */
  input?: CommandInput;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the plugin.
   */
  name: string;
  /**
   * Typed id outputs read from `data` by JSON pointer for workflow steps (fc §3.9, plan 8L
   * Decision 10). Host feature `field:commands[].outputs`.
   */
  outputs?: CommandOutput[];
  /**
   * Seconds, 1 to 60; 10 when absent.
   */
  timeoutS?: number;
  /**
   * A message key in the `en` catalogue.
   */
  title: string;
  /**
   * Whether the command returns a transaction (`project.write` for the invoker).
   */
  writes?: boolean;
}
/**
 * One declared typed-id output of a plugin command (`commands[].outputs[]`, fc §3.9, plan 8L
 * Decision 10): read from the command's returned `data` at RFC 6901 JSON pointer `pointer`,
 * then resolved and reach-checked by the server before flowing into later workflow steps.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandOutput".
 */
export interface CommandOutput {
  /**
   * Typed id kind (`branch | item | asset | job`) that the value at `pointer` must resolve to.
   */
  id: OutputIdKind;
  /**
   * `[a-z][a-zA-Z0-9_-]{0,63}`, unique within the command.
   */
  name: string;
  /**
   * RFC 6901 JSON pointer into the command's `data` (e.g. `"/clipId"`, or `""` for the root when `data` is a bare id).
   */
  pointer: string;
}
/**
 * A live alias's notice (`deprecated: {command, use}`, `fin`'s shape): `command` the full
 * spelling the call used, `use` the command's current full name.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandDeprecated".
 */
export interface CommandDeprecated {
  /**
   * The spelling the call used.
   */
  command: string;
  /**
   * The command's current name.
   */
  use: string;
}
/**
 * A command run: the host has checked `args` against the command's schema and pinned `rev`
 * to the head of `branch`. Decoded leniently (a field from a newer host is ignored).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommandRun".
 */
export interface CommandRun {
  args: unknown;
  branch: string;
  /**
   * What the invoker's editor showed (arch D50): the caller's own for `plugin.command.run`,
   * the viewer's at render for a surface write (plan 8K Task 10). Context only.
   */
  clientContext?: CommandClientContext;
  /**
   * The command's name in the manifest (not the `plugin:<id>/` registry name).
   */
  command: string;
  /**
   * The history generation of the snapshot the host read at submit (host bookkeeping, never
   * given to the plugin): a card on the run's result mints its actions at `rev` in it, and
   * none in another or without it (plan 8K Task 10).
   */
  generation?: SeenGeneration;
  project: string;
  rev: number;
  /**
   * The host's handle on the snapshot it read for this run at submit (opaque to plugins):
   * every page the run reads comes from that snapshot, of this run only, so a rewind or
   * rebuild that reaches `rev` again in a newer history is never served from an older one.
   */
  snapshot?: string;
}
/**
 * A branch generation as `plugin.command.run`'s `seenGeneration` carries it: the database's
 * incarnation and the branch's rewind count in it (fin-store's `Generation`, read alike: a
 * key it does not know is left out).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SeenGeneration".
 */
export interface SeenGeneration {
  incarnation: string;
  n: number;
}
/**
 * `tx.commit`'s answer as fin-node serves it: the [`CommittedTx`], and on a plan (`dryRun:
 * true`) whose txId is already committed `deduped: true`: the answer is that commit, not a
 * plan (the store notes [`crate::WriteOutcome::Deduped`]; spec 4 §4.9.7 question 10, #617).
 * Absent otherwise, so a commit's answer is the bare `CommittedTx`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CommitAnswer".
 */
export interface CommitAnswer {
  bindings: {
    [k: string]: string;
  };
  deduped?: boolean;
  diff: Diff;
  /**
   * The record's kind and links; omitted for an `edit`. Boxed: most txs are edits, and a
   * link would double the size of every `CommittedTx`.
   */
  link?: Link;
  /**
   * The oldest model schema that reads this value (arch D39, #637), as storage writes it:
   * absent when it equals `tx.schemaVersion`. A newer record is served as stored, with its
   * stored floor; any other is served at this version, with this version's floor. So a
   * client tells an additive step from a breaking one.
   */
  minSchemaVersion?: number;
  rev: number;
  /**
   * A committed tx with `seenRev` (arch D41, #634, the own-records rule): the largest rev `t`
   * in `[seenRev, rev]` with no other author's record in `(seenRev, t]`, the rev the author's
   * cursor may move to by the ack rule ([`crate::Store::take_seen_through`]), capped below
   * the first rev rewound since `seenGeneration` (a cursor past that rewind would refuse the
   * next write `HISTORY_REWOUND`). Absent for a plan, a refusal, a retry of a committed txId
   * and a tx without `seenRev`.
   */
  seenThrough?: number;
  tx: Tx;
}
/**
 * What one compaction run did (serialised camelCase; `waiting` and `abandoned` as
 * `[name, why]` pairs).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CompactReport".
 */
export interface CompactReport {
  /**
   * `(manifest, why)`: abandoned this run.
   */
  abandoned: [string, string][];
  /**
   * Segment files deleted, a count (`deletedTotal` on the wire, #571).
   */
  deletedTotal: number;
  /**
   * Manifests finished (phase 2).
   */
  finished: string[];
  /**
   * Manifests written (phase 1).
   */
  manifests: string[];
  packsWritten: number;
  /**
   * Segments the new manifests replace.
   */
  replaced: number;
  /**
   * Why nothing ran (not holding the lease, read-only); `skipReason` on the wire (#571:
   * `skipped` is a list everywhere else).
   */
  skipReason?: string | null;
  /**
   * `(manifest or branch, why)`: steps that wait and are retried.
   */
  waiting: [string, string][];
}
/**
 * Compaction in `fin project status`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CompactionStatus".
 */
export interface CompactionStatus {
  lastError?: string | null;
  /**
   * Unix ms of the last run that wrote or deleted something.
   */
  lastRunMs?: number | null;
  /**
   * Manifests seen while holding the lease.
   */
  pending: PendingCompaction[];
}
/**
 * One manifest as status shows it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingCompaction".
 */
export interface PendingCompaction {
  branch?: string | null;
  /**
   * Unix ms (this machine's clock, informational) when the grace period ends, once it runs.
   */
  graceEndsMs?: number | null;
  manifest: string;
  reason?: string | null;
  /**
   * `arriving` (its packs or snapshot are not all here yet), `grace`, `waiting`,
   * `abandoned` or `unreadable`.
   */
  state: string;
  writerId?: string | null;
}
/**
 * One op that cannot be carried to the head: which op of which tx, why (a reason code), the
 * record to blame when there is one (else null), and what to do. A re-run failure keeps its
 * error's `details` (an `INVALID_RANGE`'s `min` and `max`, say); other conflicts have none.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Conflict".
 */
export interface Conflict {
  againstTx?: string | null;
  /**
   * Boxed: rarely present, and it keeps `Result<_, Conflict>` small.
   */
  details?: {
    [k: string]: unknown;
  };
  fix: string;
  opIndex: number;
  reason: string;
  txId: string;
}
/**
 * The consent an entry was written under (Decisions 12 and 14): the consent revision, the
 * purposes in force (recorded ∩ current), and the weaker basis of the two purposes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ConsentStamp".
 */
export interface ConsentStamp {
  basis: Basis;
  purposes: Purposes;
  rev: number;
}
/**
 * The effective consent as `fin diagnostics show` and `diagnostics.consent` report it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ConsentState".
 */
export interface ConsentState {
  basis: Basis;
  diagnostics: Switch;
  doNotTrack: boolean;
  envPurposes: Purposes;
  /**
   * The consent revision: monotonic, persisted in `events/state.json`.
   */
  rev: number;
  training: TrainingState;
}
/**
 * CTA-861.3 content light level (`clli`), in cd/m².
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ContentLight".
 */
export interface ContentLight {
  maxCll: number;
  maxFall: number;
}
/**
 * One failing foreground/background pair on a theme.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ContrastIssue".
 */
export interface ContrastIssue {
  against: string;
  ratio: number;
  required: number;
  role: string;
}
/**
 * Contributions by kind (spec §4.2): the kinds this host consumes. Validation refuses any
 * other key as `PLUGIN_CONTRIBUTION_UNSUPPORTED`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Contributes".
 */
export interface Contributes {
  analyzers?: AnalyzerContribution[];
  captionStyles?: CaptionStyleContribution[];
  /**
   * Codec backends, once the host announces `kind:codecBackends` (8H Task 31).
   */
  codecBackends?: CodecBackendContribution[];
  commands?: CommandContribution[];
  /**
   * File commands, once the host announces `kind:fileCommands`.
   */
  fileCommands?: FileCommandContribution[];
  fontCatalogs?: FontCatalogContribution[];
  /**
   * Format template files (package paths), from host API 1.3.
   */
  formatTemplates?: string[];
  hooks?: HookContribution[];
  /**
   * Saved-prompt files (package paths), once the host announces `kind:prompts` (8J Task 10).
   */
  prompts?: string[];
  /**
   * Role files (package paths), once the host announces `kind:roles` (8J Task 9).
   */
  roles?: string[];
  /**
   * Skill files (package paths, `<slug>.md`), once the host announces `kind:skills` (8J Task 11).
   */
  skills?: string[];
  /**
   * The plugin's own slots, once the host announces `kind:slots`.
   */
  slots?: SlotContribution[];
  ui?: UiContributions;
}
/**
 * One file command, run as `plugin:<id>/<name>` in the namespace of the plugin's `commands`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileCommandContribution".
 */
export interface FileCommandContribution {
  /**
   * The input's media types (`import`, `publish`: at least one, at most 16, each once, from the
   * host's table); refused for `export`.
   */
  accepts?: string[];
  args: SchemaSubset;
  direction: FileDirection;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the plugin among file commands and the names and
   * aliases of its `commands`.
   */
  name: string;
  /**
   * The outputs' media types (`export`: at least one, at most 16, each once, from the host's
   * table); refused for `import` and `publish`.
   */
  produces?: string[];
  /**
   * Seconds, 1 to 3,600; 600 when absent.
   */
  timeoutS?: number;
  /**
   * A message key in the `en` catalogue.
   */
  title: string;
}
/**
 * A font catalog: a JSON file (`fin_fonts::FontCatalog`) in the package whose entries join the
 * server's font catalog by entry id.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontCatalogContribution".
 */
export interface FontCatalogContribution {
  /**
   * The package path of the catalog file.
   */
  file: string;
}
/**
 * A hook handler: runs through a `plugin.hook` job in the hook engine's `plugin` layer when its
 * `event` fires. `onTimeout` needs the host feature `field:hooks[].onTimeout`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookContribution".
 */
export interface HookContribution {
  /**
   * Needs `hooks:observe` naming it.
   */
  event: HookEvent;
  /**
   * `[a-z][a-z0-9-]{0,63}`: the name the SDK dispatches on (`HookRun.handler`); one plugin
   * lists each `(event, handler)` once.
   */
  handler: string;
  /**
   * What a timeout or other failure of the handler answers. Absent: `block` on every
   * blocking-before event (owner, 2026-11-15: an agent must not get a call through by
   * crashing a plugin's guard), else `allow`; `allow` marks an advisory handler.
   */
  onTimeout?: HookOnTimeout;
  /**
   * Seconds, 1 to 60; 10 when absent.
   */
  timeoutS?: number;
}
/**
 * One slot a plugin declares: its own typed value on a project, timeline, track, item or asset,
 * written only by the plugin (`slot.set`) and read by anyone who can read the project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SlotContribution".
 */
export interface SlotContribution {
  /**
   * The most bytes of the serialised value, 1 to 16384.
   */
  maxBytes: number;
  /**
   * `[a-z][A-Za-z0-9]{0,63}`, unique in the plugin; its identity is `@<publisher>/<name>:<slot>`.
   */
  name: string;
  /**
   * The kind of target the value hangs on.
   */
  on: SlotOn;
  schema: SchemaSubset;
}
/**
 * UI contributions by surface (8K), each surface its own `ui.*` kind; `ui.panels` once the
 * host announces `kind:ui.panels`. An object when present, never `null` (as the parser).
 */
export interface UiContributions {
  /**
   * Kind `ui.editors`.
   */
  editors?: UiEditor[];
  /**
   * Kind `ui.handles`.
   */
  handles?: UiHandle[];
  /**
   * Kind `ui.inspectors`.
   */
  inspectors?: Inspector[];
  /**
   * Kind `ui.keybindings`.
   */
  keybindings?: Keybinding[];
  /**
   * Kind `ui.keymaps`.
   */
  keymaps?: Keymap[];
  /**
   * Kind `ui.layouts`.
   */
  layouts?: LayoutContribution[];
  /**
   * Kind `ui.menus`.
   */
  menus?: MenuEntry[];
  /**
   * Timeline and preview overlays (kind `ui.overlays`), and clip overlays (kind
   * `ui.overlays.clip`).
   */
  overlays?: UiOverlays;
  /**
   * Kind `ui.panels`.
   */
  panels?: UiPanel[];
  /**
   * Kind `ui.railItems`.
   */
  railItems?: RailItem[];
  /**
   * Status items, badges, toasts and panes (kind `ui.surfaces`), and conversation cards
   * (kind `ui.surfaces.cards`).
   */
  surfaces?: UiSurfaces;
  /**
   * Kind `ui.themes`.
   */
  themes?: ThemeContribution[];
  /**
   * Kind `ui.tools`.
   */
  tools?: Tool[];
}
/**
 * One editor.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiEditor".
 */
export interface UiEditor {
  /**
   * `slot:<qualified slot>`, `item:<kind>` or `artifact:<kind>`.
   */
  for: string;
  /**
   * A surface id, unique among the plugin's surfaces.
   */
  id: string;
  /**
   * The id of one of the plugin's panes or panels.
   */
  surface: string;
  /**
   * A message key.
   */
  title: string;
  /**
   * The dock zones it may occupy, at least one.
   */
  zones: DockZone[];
}
/**
 * A handle on the preview or the timeline.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiHandle".
 */
export interface UiHandle {
  binds: {
    [k: string]: string;
  };
  for: string;
  id: string;
  /**
   * A message key (§5.16's lint).
   */
  label: string;
  on: On;
  shape: HandleShape;
  /**
   * A coordinate space by name (`spaces::SPACES`); an unknown one is `UI_SPACE_UNKNOWN`.
   */
  space: string;
  when?: UiExpr;
}
/**
 * A section of the inspector for a kind of selection: `item:<kind>`, `effect:<kind>` (a kernel
 * kind or a pack's qualified one) or `asset`. It groups, orders and labels params and slots;
 * the client writes them with ordinary ops as the person.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Inspector".
 */
export interface Inspector {
  entries: InspectorEntry[];
  for: string;
  id: string;
  title?: string;
  when?: UiExpr;
}
/**
 * One entry of an inspector section: a param (kernel or the plugin's own effect's) or a slot
 * path, exactly one.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InspectorEntry".
 */
export interface InspectorEntry {
  input?: FieldInput;
  /**
   * Only for the plugin's own params and slots; a kernel param keeps the host's title.
   */
  label?: string;
  param?: string;
  /**
   * `@<publisher>/<name>:<slot><pointer>`.
   */
  slot?: string;
}
/**
 * One keybinding in `contributes.ui.keybindings` or inside a `Keymap` (fc §5.5): carries no
 * label, title, or icon (`deny_unknown_fields`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Keybinding".
 */
export interface Keybinding {
  /**
   * Shell action id (never a trust action).
   */
  action?: string;
  /**
   * Platform-neutral chord (`mod+shift+k`, `space`).
   */
  chord: string;
  /**
   * Target command (bare own command or `plugin:<id>/<name>`). Exactly one of `command` and
   * `action`.
   */
  command?: string;
  when?: UiExpr;
}
/**
 * A named, complete or partial keymap selectable through `ui.keymap` (fc §5.5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Keymap".
 */
export interface Keymap {
  /**
   * The keymap's bindings (may rebind taken chords, never reserved ones).
   */
  bindings: Keybinding[];
  /**
   * Optional base keymap reference (`default` or `@publisher/pack:name`) for partial keymaps.
   */
  extends?: string;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique among the pack's keymaps.
   */
  name: string;
  /**
   * A message key in the `en` catalogue for the keymap's display name.
   */
  title: string;
}
/**
 * One layout contribution under `contributes.ui.layouts` (fc §5.7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LayoutContribution".
 */
export interface LayoutContribution {
  /**
   * Dock zone arrangements (each zone at most once).
   */
  docks: DockAssignment[];
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
   */
  name: string;
  /**
   * Optional message key in the plugin's `en` catalogue.
   */
  title?: string;
}
/**
 * One dock zone's assignment inside a layout (fc §5.7): names a closed [`DockZone`], ordered
 * surface references, and an optional fractional size in `(0, 1]`. Never carries coordinates.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DockAssignment".
 */
export interface DockAssignment {
  /**
   * Optional fraction of the available dock axis, strictly greater than 0 and at most 1; not
   * allowed on `floating` or `window:secondary`.
   */
  sizeFraction?: number;
  /**
   * Surface refs (`@<publisher>/<pack>:<surface>` or bare content name for a kernel/own surface).
   */
  surfaces: string[];
  zone: DockZone;
}
/**
 * One entry in `contributes.ui.menus` (fc §5.5): places one of the pack's own commands or a
 * shell action, with no label, title, or icon override.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MenuEntry".
 */
export interface MenuEntry {
  /**
   * A shell action id (`timeline.clip.split`, `transport.play`), never a trust action.
   */
  action?: string;
  /**
   * Host-context bindings for command arguments, ids only (valid only with `command`).
   */
  args?: {
    [k: string]: Bind;
  };
  /**
   * One of the plugin's own commands (bare name or `plugin:<own-id>/<name>`). Exactly one of
   * `command` and `action`.
   */
  command?: string;
  /**
   * Optional visual group name (`[a-z0-9][a-z0-9-]{0,63}`).
   */
  group?: string;
  /**
   * Optional sort order within the group.
   */
  order?: number;
  when?: UiExpr;
  /**
   * Where the entry appears: `palette`, `context:<target>`, or `toolbar:<zone>`.
   */
  where: string;
}
/**
 * `contributes.ui.overlays`: timeline and preview overlays (kind `ui.overlays`), and clip
 * overlays (`clip`, kind `ui.overlays.clip`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiOverlays".
 */
export interface UiOverlays {
  /**
   * Kind `ui.overlays.clip`.
   */
  clip?: ClipOverlay[];
  preview?: Overlay[];
  timeline?: Overlay[];
}
/**
 * A timeline or preview overlay.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Overlay".
 */
export interface Overlay {
  /**
   * An artifact kind (a built-in name or `@<publisher>/<name>:<kind>`); with `marks`.
   */
  artifact?: string;
  as: MarkShape;
  id: string;
  /**
   * A message key naming the lane.
   */
  label?: string;
  /**
   * The artifact's mark set.
   */
  marks?: string;
  /**
   * A slot path `@<publisher>/<name>:<slot><pointer>`, instead of `artifact`.
   */
  slot?: string;
  /**
   * A coordinate space by name (`spaces::SPACES`); an unknown one is `UI_SPACE_UNKNOWN`.
   */
  space: string;
  when?: UiExpr;
}
/**
 * One panel.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiPanel".
 */
export interface UiPanel {
  /**
   * The plugin's own commands it may run (`command.run`).
   */
  commands?: string[];
  /**
   * The panel document: a relative path to an `.html` file of the package.
   */
  entry: string;
  /**
   * A surface id, unique among the plugin's surfaces.
   */
  id: string;
  /**
   * Whether the instance outlives its hidden view (default `false`).
   */
  keepAlive?: boolean;
  minSize?: DensitySize;
  preferredSize?: DensitySize;
  /**
   * Whether `ui.reveal` may ask clients to show it (fc §5.15; default `false`). Host feature
   * `field:ui.surfaces[].revealable`.
   */
  revealable?: boolean;
  /**
   * A message key.
   */
  title: string;
  /**
   * The bridge methods it calls ([`BRIDGE_METHODS`]); the server refuses any other.
   */
  uses?: string[];
  /**
   * The dock zones it may occupy, at least one ([`DockZone`] names; anything else, a layer
   * over the preview among them, is refused).
   */
  zones: DockZone[];
}
/**
 * Minimum or preferred size of a pane or panel in the host's density units (fc §5.16).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DensitySize".
 */
export interface DensitySize {
  height: number;
  width: number;
}
/**
 * A left-rail entry.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RailItem".
 */
export interface RailItem {
  icon: string;
  id: string;
  label: string;
  opens: RailTarget;
  when?: UiExpr;
}
/**
 * `contributes.ui.surfaces`: status items, badges, toasts and panes (kind `ui.surfaces`), and
 * conversation cards (`cards`, kind `ui.surfaces.cards`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiSurfaces".
 */
export interface UiSurfaces {
  badges?: Badge[];
  /**
   * Kind `ui.surfaces.cards`.
   */
  cards?: UiCard[];
  panes?: Pane[];
  statusItems?: StatusItem[];
  toasts?: Toast[];
}
/**
 * One conversation card (`ui.surfaces.cards`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiCard".
 */
export interface UiCard {
  /**
   * The plugin's own command whose result the card renders, by name.
   */
  for: string;
  state: SchemaSubset;
  /**
   * The tree, in the closed vocabulary; `{state}` bindings read the command's result.
   */
  tree: Element[];
}
/**
 * Text: a message key with bound parameters, or a bound value shown as plain text.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Text".
 */
export interface Text {
  content?: Bind;
  key?: string;
  params?: {
    [k: string]: Bind;
  };
}
/**
 * A state-driven side pane: a tree of the vocabulary.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Pane".
 */
export interface Pane {
  /**
   * Default dock zone for this pane (requires `zones` and must be in `zones`).
   */
  defaultZone?: DockZone;
  dependsOn?: string[];
  icon?: string;
  id: string;
  /**
   * Minimum size in the host's density units (fc §5.16).
   */
  minSize?: DensitySize;
  /**
   * Preferred size in the host's density units (fc §5.16).
   */
  preferredSize?: DensitySize;
  /**
   * Whether an agent or command may ask clients to show this pane via `ui.reveal` (fc §5.15).
   * Absent defaults to `false`. Host feature `field:ui.surfaces[].revealable`.
   */
  revealable?: boolean;
  state?: SchemaSubset;
  title: string;
  tree: Element[];
  when?: UiExpr;
  /**
   * Dock zones this pane supports (fc §5.7).
   */
  zones?: DockZone[];
}
/**
 * A status-bar entry: an icon, text and progress, and a command its click runs.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StatusItem".
 */
export interface StatusItem {
  command?: CommandCall;
  dependsOn?: string[];
  icon?: string;
  id: string;
  label: string;
  progress?: Bind;
  state?: SchemaSubset;
  text?: Text;
  when?: UiExpr;
}
/**
 * A transient notice, raised by the `ui.notify` host call.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Toast".
 */
export interface Toast {
  id: string;
  level?: ToastLevel;
  message: string;
}
/**
 * One theme entry under `contributes.ui.themes` (fc §5.6).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThemeContribution".
 */
export interface ThemeContribution {
  /**
   * Base palette (`light` or `dark`); missing tokens fall back to it.
   */
  base: ThemeBase;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
   */
  name: string;
  /**
   * Optional message key in the plugin's `en` catalogue.
   */
  title?: string;
  /**
   * Token overrides over [`super::tokens::TOKEN_ROLES`].
   */
  tokens?: {
    [k: string]: TokenValue;
  };
}
/**
 * A tool on the preview or the timeline.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Tool".
 */
export interface Tool {
  commit: ToolCommit;
  /**
   * A name from the host's cursor set (sub-project 9's).
   */
  cursor: string;
  draft?: Draft;
  gesture: Gesture;
  /**
   * A name from the host's icon set.
   */
  icon: string;
  id: string;
  /**
   * A chord that activates the tool; its grammar and the reserved chords are 8K Task 5's.
   */
  keybinding?: string;
  /**
   * A message key (§5.16's lint).
   */
  label: string;
  on: On;
  options?: GestureOption[];
  pick?: PickTarget;
  /**
   * A coordinate space by name (`spaces::SPACES`); an unknown one is `UI_SPACE_UNKNOWN`.
   */
  space: string;
  /**
   * A message key: the tool's name in the toolbar and its tooltip.
   */
  title: string;
  when?: UiExpr;
}
/**
 * The command a tool runs on release.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ToolCommit".
 */
export interface ToolCommit {
  /**
   * Arguments bound as a button's; never the geometry's.
   */
  args?: {
    [k: string]: Bind;
  };
  /**
   * One of the plugin's own commands.
   */
  command: string;
}
/**
 * What the host draws while the gesture runs: a mark shape or the plugin's handles, exactly
 * one.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Draft".
 */
export interface Draft {
  /**
   * Ids of the plugin's `ui.handles`.
   */
  handles?: string[];
  shape?: MarkShape;
}
/**
 * A structured, machine-readable error. `code` is a stable `SCREAMING_SNAKE` string.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CoreError".
 */
export interface CoreError {
  /**
   * The class the server stamped from its catalogue row (#323 Task 3b), kept from the frame
   * so `fin` can exit by it for a code it does not know; its own row wins for a known one.
   * An open string: a class name this reader does not know reads as `internal`.
   */
  class?: string;
  code: string;
  /**
   * An object (arch §19; the output conventions type it so, #571).
   */
  details: {
    [k: string]: unknown;
  };
  fix?: string;
  message: string;
}
/**
 * What an entry is about: the project, branch and transaction it joins the op log on, the
 * author (keyed-hashed: `FIN_AUTHOR` is free text) and the actor.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Ctx".
 */
export interface Ctx {
  actor?: Actor;
  author?: Hashed;
  branch?: BranchId;
  project?: ProjectId;
  txId?: IdRef;
}
/**
 * One layer's customisation: the `customise` key of `settings.json` (`user`), the whole
 * `server/customise.json` (`server`), and the `local` layer's rows.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CustomiseDoc".
 */
export interface CustomiseDoc {
  /**
   * Aliases by alias kind, then short name, to a qualified id.
   */
  names?: {
    [k: string]: {
      [k: string]: string;
    };
  };
  profiles?: ActiveProfiles;
  /**
   * Kernel values by key (`ui.theme`), and plugin settings by `@pub/name:<key>`.
   */
  values?: {
    [k: string]: unknown;
  };
}
/**
 * Everything the TypeScript mirror and the reference page are generated from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "CustomiseExport".
 */
export interface CustomiseExport {
  aliasKinds: AliasKindRow[];
  capabilities: CapabilityPattern[];
  keyNamePattern: string;
  keys: KernelKey[];
  modalities: Modality[];
  version: number;
}
/**
 * One kernel key.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KernelKey".
 */
export interface KernelKey {
  /**
   * Whether a non-human caller of `customise.get` sees it (§4.8).
   */
  agentVisible: boolean;
  class: PrecedenceClass;
  /**
   * The batch that reads it.
   */
  consumer: string;
  default: KeyDefault;
  /**
   * Whether it is guarded (§4.3): never project-settable, watched for edits outside
   * `customise.set` (§4.2) and pinned where §4.7 says.
   */
  guarded: boolean;
  /**
   * Its name; a parameterised row ends with its parameter's placeholder (`.<capability>`).
   */
  name: string;
  param?: KeyParam;
  /**
   * Whether it is a person's own interface value (sp9 P6): set in the `user` layer only, by
   * that person's device without `settings.admin`. Never project-settable ([`checked`]).
   */
  personal: boolean;
  /**
   * Whether a trusted project file may set it (§4.3).
   */
  projectSettable: boolean;
  type: KeyValueType;
}
/**
 * The backend that decoded the original, and its class.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DecoderUsed".
 */
export interface DecoderUsed {
  backend: string;
  class: VendorClass;
}
/**
 * Where the export would be written and the room there (Decision 17; `finisherd` checks the
 * rules and measures the volumes).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DestinationFact".
 */
export interface DestinationFact {
  file: ExportFile;
  /**
   * Free bytes on the destination's volume.
   */
  freeBytes: number;
  /**
   * What is wrong with the destination itself, when anything is.
   */
  problem?: DestinationProblem;
  /**
   * Free bytes on the server-data volume (the job's `out/`).
   */
  serverDataFreeBytes: number;
}
/**
 * Where the export was written (Decision 17): inside the project by its project-relative
 * path, outside it by the file name only (never a path).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportFile".
 */
export interface ExportFile {
  external: boolean;
  /**
   * The file name, when `external`.
   */
  name?: string;
  /**
   * The project-relative path, when not `external`.
   */
  path?: string;
}
/**
 * A device node a profile may open (spec §8.10 GPU rows).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DeviceRule".
 */
export interface DeviceRule {
  access: DeviceAccess;
  path: string;
}
/**
 * `diagnostics.status` (`fin diagnostics show`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DiagnosticsReport".
 */
export interface DiagnosticsReport {
  blobBytes: number;
  /**
   * Blobs on disk and their bytes (they count against `maxMiB` too).
   */
  blobs: number;
  /**
   * Entries stored per kind (`byKind`).
   */
  byKind: {
    [k: string]: number;
  };
  /**
   * Every project this server was told about, with its flag now (`byProject`).
   */
  byProject: {
    [k: string]: ProjectPolicy;
  };
  /**
   * The `j-*` files' bytes (blobs not included).
   */
  bytes: number;
  code?: string;
  consent: ConsentState;
  /**
   * Entries dropped since the journal opened (`droppedTotal`).
   */
  droppedTotal: number;
  /**
   * The `j-*` files (`filesTotal`).
   */
  filesTotal: number;
  newestAt?: number;
  /**
   * The oldest entry's `ts` and the newest's (ms since the epoch): `oldestAt`, `newestAt`.
   */
  oldestAt?: number;
  /**
   * Entries not written since the journal opened because their project's flag was not
   * known (not open here): not drops, but a sign a caller forgot to open a project.
   */
  skippedUnknownProject?: number;
  state: JournalState;
}
/**
 * Closes one listing of `dir` (Decision 25): every entry of that listing precedes it in the
 * job's batches. `complete: false` (an error, a timeout, a placeholder or automount
 * directory, a nested mount unmounted or replaced) marks nothing missing; `code` says why.
 * `entries` counts the listing's entries. `volume`: the volume measured at `dir` when it is a
 * nested mount root (Decision 17, per directory), which the indexer keeps as
 * [`KnownDir::volume`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DirDone".
 */
export interface DirDone {
  code?: string;
  complete: boolean;
  dir: RawRel;
  entries: number;
  mtimeNs?: string;
  volume?: VolumeIdentity;
}
/**
 * Raw components below a library root, outermost first (empty for the root): base64 of each name's bytes (Unix bytes; Windows UTF-16 as WTF-8).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RawRel".
 */
export interface RawRel {
  components: string[];
}
/**
 * A root's volume (Decision 15), measured at add and refreshed at each full scan.
 *
 * - `key`: BLAKE3-16 (hex) of the OS's identity fields ([`crate::volume::key`]); the raw
 *   fields are never stored;
 * - `kind`: the filesystem type (`apfs`, `smbfs`, `ext4`, `nfs4`, `NTFS`, …);
 * - `dev_id`: the device id, informational only (never compared alone);
 * - `mount_root`: the root is a mount root (Decision 17's unmount rule);
 * - `enumeration`: how directories are read (`getdents64`, `getattrlistbulk`, a Windows
 *   information class, `fake`);
 * - `root_file_id`, `sample`: the root's file id and up to 16 top-level entries, to confirm a
 *   key change.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VolumeIdentity".
 */
export interface VolumeIdentity {
  caseSensitive: boolean;
  devId: string;
  enumeration: string;
  key: string;
  kind: string;
  mountRoot: boolean;
  remote: boolean;
  rootFileId?: string;
  sample: SampleEntry[];
}
/**
 * One top-level entry of a root, kept to confirm a volume change (Decision 17). No name:
 * entries are matched by file id, size and mtime.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SampleEntry".
 */
export interface SampleEntry {
  fileId?: string;
  mtimeNs: string;
  size: number;
}
/**
 * A Dolby Vision configuration record (`dvcC`/`dvvC`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DolbyVision".
 */
export interface DolbyVision {
  baseLayer: boolean;
  /**
   * The base layer's signal compatibility id (8.1 HDR10, 8.4 HLG, …).
   */
  compatibility: number;
  enhancementLayer: boolean;
  level: number;
  profile: number;
  rpu: boolean;
}
/**
 * [`Store::drop_many`]'s answer: the group's `drop` records on the target, in order (planned
 * and rolled back for a dry run); a retry answers the stored ones.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DropManyReport".
 */
export interface DropManyReport {
  committed: CommittedTx[];
  groupId: string;
}
/**
 * [`Store::drop_many`]'s request (finisherd's `dropMany`, internal).
 *
 * - `tx_id`: the idempotency key, the group id; the records are `<groupId>-<n>` and the
 *   store dedupes on `<groupId>-1`;
 * - `author`: the records' author;
 * - `from`, `into`: branch references, as [`crate::DropReq`]'s;
 * - `drops`, `undrops`: origin roots, as [`crate::DropReq`]'s, at most
 *   [`MAX_DROP_GROUP_IDS`] together; sorted and deduplicated, drops first, then cut into
 *   records of at most `MAX_DROP_IDS` ids;
 * - `dry_run`: plan against the local database and keep nothing, on a follower too;
 * - `args_hash`: the command input's hash over the whole request (required), stored on
 *   every record's intent;
 * - `source_generation`: as [`crate::DropReq`]'s, checked once for the whole group.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DropManyReq".
 */
export interface DropManyReq {
  argsHash: string;
  author: string;
  drops?: string[];
  dryRun?: boolean;
  from: string;
  into: string;
  sourceGeneration?: Generation;
  txId: string;
  undrops?: string[];
}
/**
 * A branch generation as a caller holds it: the database's incarnation and the branch's
 * rewind count in it (module docs).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Generation".
 */
export interface Generation {
  incarnation: string;
  n: number;
}
/**
 * [`Store::drop`](crate::Store::drop)'s request (`history.drop`, plan 5E Decision 5).
 *
 * - `tx_id`: the idempotency key, the `drop` record's txId;
 * - `author`: the record's author;
 * - `into`: the branch the rejection binds (a reference; the record is written there);
 * - `from`: the source branch (a reference; it may be archived);
 * - `drops`, `undrops`: origin-root txIds of records on `from`'s lineage after its common
 *   point with `into`, at least one in all; sorted and deduplicated at write;
 * - `dry_run`: plan against the local database and keep nothing, on a follower too;
 * - `args_hash`: the command input's hash, stored on the record's intent; a retry of the
 *   txId with another hash is `IDEM_KEY_REUSED`;
 * - `source_generation`: the generation of `from` the caller planned at (a review plan's
 *   `source.generation`, #355): any rewind of `from` since is `HISTORY_REWOUND` and nothing is
 *   written (`history::check` from `u64::MAX`). A retry of a written txId answers from the log
 *   whatever it says.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DropReq".
 */
export interface DropReq {
  argsHash?: string;
  author: string;
  drops?: string[];
  dryRun?: boolean;
  from: string;
  into: string;
  sourceGeneration?: Generation;
  txId: string;
  undrops?: string[];
}
/**
 * A platform decoder the probe dropped from every row of a codec: its one-frame fixture did
 * not decode (`failed`: it did not open, erred or gave no frame) or passed the decode deadline
 * (`hung`). Names only (owner decision 7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "DroppedDecoder".
 */
export interface DroppedDecoder {
  backend: string;
  class: VendorClass;
  codec: VideoCodec;
  /**
   * `failed` or `hung` (a decoder that did not open is `failed`).
   */
  reason: ExclusionReason;
}
/**
 * How far an effect draws past its layer, in timeline pixels per side (pl §10.4): `pad`, or
 * `padParam`, a `number` parameter whose value is the pad. At most 512 either way.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectBounds".
 */
export interface EffectBounds {
  pad?: number;
  padParam?: string;
}
/**
 * An `effects` entry.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectContribution".
 */
export interface EffectContribution {
  /**
   * Output larger than the layer: a fixed pad, or the `number` parameter that gives it.
   */
  bounds?: EffectBounds;
  /**
   * At most 4, each naming an `assetRef` parameter.
   */
  inputs?: AssetInput[];
  /**
   * The bare kind, `[a-z][A-Za-z0-9]{0,63}`, not a built-in reserved at the lowest host the pack admits; unique among the pack's shader kinds.
   */
  kind: string;
  /**
   * Its parameters, one `vec4f` slot each from byte 64 of binding 0, in this order.
   */
  params?: PackParam[];
  /**
   * At most 8, each `same` or `{"level": k}`; one `same` pass at `main` when absent.
   */
  passes?: StagePassContribution[];
  /**
   * `1`: stage ABI 1.
   */
  stageAbi: number;
  /**
   * At most 4 PNGs, 4,096² each and 64 MiB decoded in all.
   */
  textures?: StaticTexture[];
  /**
   * The package path of the WGSL module, written against `stage_abi_1.wgsl`.
   */
  wgsl: string;
}
/**
 * One parameter of a pack effect, transition or generator.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PackParam".
 */
export interface PackParam {
  /**
   * Whether keyframes may animate it: `true` for `number`, `color` and `vec2` when absent,
   * `false` otherwise.
   */
  animatable?: boolean;
  /**
   * Required for every type but `assetRef`, which has none.
   */
  default?: PackParamValue;
  /**
   * An `assetRef`'s asset kinds.
   */
  kinds?: string[];
  max?: PackParamBound;
  /**
   * A `number`'s or `vec2`'s inclusive bounds.
   */
  min?: PackParamBound;
  /**
   * 1 to 64 bytes, no `.`, `#` or control character, not `enabled` in an effect; unique in the entry.
   */
  name: string;
  /**
   * `number`, `bool`, `enum`, `color`, `vec2` or `assetRef` (the pack subset).
   */
  type: string;
  /**
   * A unit shown beside the value.
   */
  unit?: string;
  /**
   * An `enum`'s values.
   */
  values?: string[];
}
/**
 * One pass of a shader entry: a fragment entry point of its WGSL module and the size it
 * writes. Passes run in declaration order; the last writes the stage's result.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StagePassContribution".
 */
export interface StagePassContribution {
  /**
   * The `@fragment` function's name.
   */
  entry: string;
  /**
   * `same` when absent.
   */
  size?: PassSize;
}
/**
 * A static texture in the package: a PNG (8 or 16 bit), read as raw values with no colour
 * conversion (pl §10.4), bound after the host's inputs and the passes, in declaration order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StaticTexture".
 */
export interface StaticTexture {
  /**
   * The package path of the PNG.
   */
  file: string;
  /**
   * A label for diagnostics; the WGSL binding is `texture_<i>`, by declaration order.
   */
  name: string;
}
/**
 * One enabled effect with its parameters resolved at the plan's time. `params` holds the
 * effect's stored and keyframed parameters (the registry's defaults fill the rest).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EffectPlan".
 */
export interface EffectPlan {
  id: string;
  kind: string;
  params?: {
    [k: string]: PlanValue;
  };
}
/**
 * An encoder that encoded the capability probe's test clip (plan 6B-1 Decision 19).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EncoderCaps".
 */
export interface EncoderCaps {
  adapter?: AdapterId;
  backend: string;
  class: VendorClass;
  codec: VideoCodec;
  /**
   * A hardware encoder's quality environment (#285): the worker's `env_id` digest of its
   * adapter's full driver version and the OS build, which `finisherd` keys its quality
   * results by. Absent for software encoders, and when the worker could not read them (the
   * encoder is then never qualified: exports use software).
   */
  envId?: string;
  exportQuality?: ExportQuality;
  /**
   * Runs on hardware (VideoToolbox, a hardware MFT, Microsoft's own hardware MFT); the
   * `hwenc` pool and the proxy kind's resources key on it (Tasks 9, 14).
   */
  hw: boolean;
  /**
   * Intra-only frames per second at 540p, measured on the test clip (Decision 8).
   */
  intraFps?: number;
  /**
   * Can encode every frame as a keyframe.
   */
  intraOnly: boolean;
  /**
   * Concurrent sessions that opened, up to 4; absent when not counted.
   */
  sessionLimit?: number;
}
/**
 * An encoder row's export quality in the capability answer `finisherd` serves (filled from its
 * server data, never by the worker): whether it passed this machine's current check, its worst
 * frame and when it ran (RFC 3339). A failure carries `gpuDriver` guidance.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportQuality".
 */
export interface ExportQuality {
  at: string;
  guidance?: Guidance;
  pass: boolean;
  psnr: number;
  ssim: number;
}
/**
 * One encoder's check.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EncoderCheck".
 */
export interface EncoderCheck {
  adapter?: AdapterId;
  backend: string;
  /**
   * Stream bytes.
   */
  bytes: number;
  class: VendorClass;
  /**
   * The error code of an `encode` or `decode` failure.
   */
  code?: string;
  codec: VideoCodec;
  /**
   * The environment the check ran under: the worker's [`env_id`] for the encoder's adapter
   * (absent when it could not be read). `finisherd` keeps a verdict only when it is the row's.
   */
  envId?: string;
  failure?: QualifyFailure;
  /**
   * Frames encoded a second (encode only).
   */
  fps: number;
  /**
   * The first frame at fault, when one is.
   */
  frame?: number;
  /**
   * Frames that came back.
   */
  frames: number;
  pass: boolean;
  /**
   * Absent when no frame came back to measure.
   */
  worst?: QualityWorst;
}
/**
 * The worst frame's measures (PSNR in dB, capped at [`PSNR_CAP`]; SSIM of luma).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "QualityWorst".
 */
export interface QualityWorst {
  psnr: number;
  ssim: number;
}
/**
 * `media.encoderQuality` params: the encoders to check (`backend`, `codec`); empty checks every
 * hardware video encoder the worker's own probe lists.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EncoderQualityParams".
 */
export interface EncoderQualityParams {
  encoders?: BackendRef[];
}
/**
 * What `media.encoderQuality` answers: one check per encoder, made by `checkVersion`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EncoderQualityResult".
 */
export interface EncoderQualityResult {
  checkVersion: number;
  checks: EncoderCheck[];
}
/**
 * A project's status as fin-node serves it (`status()`, `takeover()` and the `status` event:
 * `project.status`, `project.takeover`, `project.events`): the store's [`ProjectStatus`] with
 * the server's font summary merged in (`fonts`, and its warnings after the store's; 4C
 * Decision 34) and, from `status()` only, `busy`. fin-node merges the parts as JSON; this type
 * names the result for the schema.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectStatusView".
 */
export interface ProjectStatusView {
  /**
   * `project.status` only (absent elsewhere; finisherd adds it): the automatic refreshes of a
   * changed original committed since the project opened on this server, oldest first (the
   * `system:refresh` records, 6E Task 29).
   */
  autoRefreshed?: Refreshed[];
  /**
   * This server's beat in the project: its age and the last fencing check's trouble.
   */
  beat: BeatState;
  branches: BranchStatus[];
  /**
   * `status()` only (absent elsewhere): the long call running now, `null` when none is. The
   * rest is then the status cached after the last tick or long call.
   */
  busy?: Busy | null;
  /**
   * Pending compaction manifests, the last run, its last problem.
   */
  compaction: CompactionStatus;
  exportError?: CoreError | null;
  /**
   * What the project's font pins lack on this server; absent until the server has read the
   * project's pins.
   */
  fonts?: FontsSummary;
  /**
   * Foreign files, relative to the project folder.
   */
  foreign: string[];
  /**
   * The last import pass's error (a record that cannot be applied, an unlistable folder).
   */
  importError?: CoreError | null;
  /**
   * The database's incarnation: with a branch's `generation`, what a caller passes to
   * commit against what it read (`Generation`). New whenever the database is rebuilt.
   */
  incarnation: string;
  /**
   * Unix ms of the last export that wrote a segment (this process).
   */
  lastExportMs?: number | null;
  /**
   * The branch leases by branch id ([`Store::lease_states`]): `main` always, and every
   * other branch this server holds, saw held or stale elsewhere, or lost (spec 4 §4.9.3
   * "Status").
   */
  leases: {
    [k: string]: LeaseState;
  };
  /**
   * Segments neither imported nor set aside yet (beyond a fork, behind a gap).
   */
  pending: string[];
  projectId: string;
  quarantine: QuarantineSummary;
  /**
   * The project's reason (`NEWER_FORMAT`, `OLD_LAYOUT`, `IMPORT_ERROR`, a fork or a conflict
   * copy scoped to `main`, …); a branch's own, its lease's included, is `branches[].readOnly`.
   */
  readOnly?: ReadOnly | null;
  /**
   * By branch id: the device each lease held here as a relay is held for (`relayFor`, spec
   * 4 §4.9.4); absent while no relay is held.
   */
  relays?: {
    [k: string]: string;
  };
  storage: StorageKind;
  storageWarning?: string | null;
  /**
   * Folder branch directories waiting for their `branch` record (never read-only).
   */
  unknownBranches: string[];
  /**
   * Missing predecessor segments (gaps): imported once they arrive.
   */
  waiting: string[];
  warnings: StatusWarning[];
}
/**
 * One automatic refresh in a status (`ProjectStatusView::auto_refreshed`): the asset, when it
 * was committed here, its record's txId and the branch id it was written on.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Refreshed".
 */
export interface Refreshed {
  asset: string;
  branch: string;
  /**
   * A timestamp (the output conventions, #571): `format: unix-ms`.
   */
  refreshedAt: number;
  txId: string;
}
/**
 * A project's font summary (fin-node, 4C Decision 34): the pinned files missing on this
 * server, being fetched, and whose fetch failed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontsSummary".
 */
export interface FontsSummary {
  failed: FontFailed[];
  fetching: FontFetching[];
  missing: FontMissing[];
}
/**
 * A pinned font file whose fetch failed, retried after `retry_at` (unix ms).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFailed".
 */
export interface FontFailed {
  key: string;
  reason: string;
  /**
   * A timestamp (the output conventions, #571): `format: unix-ms`.
   */
  retryAt: number;
  sha256: string;
}
/**
 * A pinned font file being fetched (queued: `bytes` 0): `bytes` of `total` so far.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFetching".
 */
export interface FontFetching {
  bytes: number;
  key: string;
  sha256: string;
  total: number;
}
/**
 * A pinned font file not available: `key` (the face key), its `sha256` and why (`offline`,
 * `notInCatalog`, `notFetched`, `damaged`, `hashMismatch`, or an asset file's problem).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontMissing".
 */
export interface FontMissing {
  key: string;
  reason: string;
  sha256: string;
}
/**
 * Records set aside now (`current` quarantine rows).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "QuarantineSummary".
 */
export interface QuarantineSummary {
  count: number;
  /**
   * `folder`, `local`, `foreign`.
   */
  origins: string[];
  /**
   * Count per reason (`STALE_EPOCH`, `MALFORMED`, `DIVERGED_TAIL`, `SUPERSEDED`,
   * `CONFLICT_COPY`, `ID_COLLISION`, `IMPORTED`, `SALVAGED`, `MISSING_FROM_FOLDER`).
   */
  reasons: {
    [k: string]: number;
  };
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReadOnly".
 */
export interface ReadOnly {
  fix: string;
  reason: ReadOnlyReason;
}
/**
 * One status warning (`StatusWarning` in the schema). The store's carry a code and a message; the server's font warnings
 * (fin-node, 4C Decision 34) also `details` and a `fix`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StatusWarning".
 */
export interface StatusWarning {
  code: string;
  details?: {
    [k: string]: unknown;
  };
  fix?: string;
  message: string;
}
/**
 * The encoder that made an entry (proxies), for diagnostics and the export rule that a
 * `gpu`-encoded file never leaves the cache.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EntryEncoder".
 */
export interface EntryEncoder {
  backend: string;
  class: VendorClass;
}
/**
 * One payload file of an entry.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EntryFile".
 */
export interface EntryFile {
  /**
   * BLAKE3 of the file, 64 lower-case hex digits.
   */
  blake3: string;
  bytes: number;
  /**
   * `[A-Za-z0-9_][A-Za-z0-9._-]{0,63}`, not `meta.json`.
   */
  name: string;
}
/**
 * An entry's `meta.json` (spec §7.2): the key and its input, the files and, for proxies, the
 * original's `MediaInfo`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "EntryMeta".
 */
export interface EntryMeta {
  /**
   * Unix milliseconds.
   */
  createdAt: number;
  decoderClass: VendorClass;
  encoder?: EntryEncoder;
  files: EntryFile[];
  fingerprint: string;
  key: string;
  /**
   * The original's `MediaInfo` (proxies: rotation and pixel aspect are applied from it).
   */
  media?: MediaInfo;
  params: unknown;
  recipe: string;
  recipeVersion: number;
  renderVersion: number;
  /**
   * How an HDR source was brought to SDR (proxies, plan 6B-1 Decision 9); absent for SDR.
   */
  toneMapped?: ToneMapped;
}
/**
 * What a media file is (spec §6.3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaInfo".
 */
export interface MediaInfo {
  audio?: AudioTrackInfo;
  container: ContainerKind;
  /**
   * Seconds: the longest interpreted track after edit lists.
   */
  duration: Rational;
  fragmented?: boolean;
  ignored?: IgnoredTrack[];
  video?: VideoTrackInfo;
}
/**
 * A track `fin-container` does not interpret (a second video or audio track, timecode, …).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "IgnoredTrack".
 */
export interface IgnoredTrack {
  /**
   * The `hdlr` handler type (`vide`, `soun`, `tmcd`, …).
   */
  handler: string;
  id: number;
}
/**
 * The first video track.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VideoTrackInfo".
 */
export interface VideoTrackInfo {
  bitDepth: number;
  chroma: Chroma;
  codec: VideoCodec;
  /**
   * The sample entry's coded size.
   */
  coded: Size;
  colour: ColourTags;
  /**
   * `coded` after the pixel aspect and the rotation ([`display_size`]).
   */
  display: Size;
  /**
   * The sample entry type (`av01`, `hvc1`, …).
   */
  fourcc: string;
  /**
   * Frames presented, after edit lists.
   */
  frames: number;
  hdr?: HdrInfo;
  /**
   * An ICC profile was given instead of code points (`colr` `prof`/`rICC`).
   */
  icc?: boolean;
  level?: number;
  /**
   * Frames per second of the most common frame duration.
   */
  nominalRate: Rational;
  /**
   * Horizontal over vertical spacing (`pasp`); 1 when absent.
   */
  pixelAspect: Rational;
  profile?: number;
  rotation: Rotation;
  /**
   * Frame durations differ by more than 0.1 % (the last frame ignored).
   */
  vfr: boolean;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Size".
 */
export interface Size {
  height: number;
  width: number;
}
/**
 * HDR metadata a source carries (kept for HDR export later, spec §10.1).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HdrInfo".
 */
export interface HdrInfo {
  contentLight?: ContentLight;
  dolbyVision?: DolbyVision;
  mastering?: MasteringDisplay;
}
/**
 * SMPTE ST 2086 mastering display colour volume (`mdcv`), in the box's own units:
 * chromaticities in 0.00002, luminance in 0.0001 cd/m².
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MasteringDisplay".
 */
export interface MasteringDisplay {
  maxLuminance: number;
  minLuminance: number;
  /**
   * `[x, y]` for green, blue, red (the box's order).
   *
   * @minItems 3
   * @maxItems 3
   */
  primaries: [[number, number], [number, number], [number, number]];
  /**
   * @minItems 2
   * @maxItems 2
   */
  whitePoint: [number, number];
}
/**
 * One journal entry (Decision 2), as read from disk: `payload` is a `Value` (whose schema
 * is [`AnyPayload`]'s). In memory a payload is an [`AnyPayload`], and the journal's writer
 * thread serialises an [`EnvelopeRef`], which has the same JSON.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Envelope".
 */
export interface Envelope {
  consent: ConsentStamp;
  ctx?: Ctx;
  id: Ulid;
  kind: KindName;
  /**
   * The kind's payload version.
   */
  kv: number;
  payload: AnyPayload;
  session: Ulid;
  source: Source;
  /**
   * Milliseconds since the Unix epoch, UTC.
   */
  ts: number;
  /**
   * [`ENVELOPE_VERSION`].
   */
  v: number;
}
/**
 * The library's patterns, as stored and as sent to a scan worker.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExcludeSpec".
 */
export interface ExcludeSpec {
  /**
   * The root's case sensitivity: keys and patterns are folded when `false`.
   */
  caseSensitive: boolean;
  exclude?: string[];
  include?: string[];
}
/**
 * A hardware encoder the probe found but left out: it failed its test clip, so neither the
 * proxy codec choice nor `hwenc` counts it. Names and the error's code only (owner decision
 * 7: no OS string).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExcludedEncoder".
 */
export interface ExcludedEncoder {
  backend: string;
  class: VendorClass;
  /**
   * The error's code (`ENCODE_FAILED`, `ENCODER_HUNG`, `CODEC_UNAVAILABLE`, …).
   */
  code: string;
  codec: VideoCodec;
  reason: ExclusionReason;
}
/**
 * What an open must find (Decision 19 step 3): the catalogued size, mtime and, when the
 * catalog has one, file id. TS `ExpectWire`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Expect".
 */
export interface Expect {
  /**
   * The catalogued entry's device (`ScanEntry.dev`). Nested mounts are catalogued, so the
   * opener crosses them and checks the opened handle against this device; without one,
   * the handle must be on the root's mount.
   */
  dev?: string;
  fileId?: string;
  mtimeNs: string;
  size: number;
}
/**
 * `media.exportCheck` v1: check the export bound as [`media_probe_input`] against `expect`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportCheckParams".
 */
export interface ExportCheckParams {
  /**
   * What the render worker's report says of the export.
   */
  expect: ExportExpect;
  /**
   * The in-process check's fingerprint of the export (the host checks the binding against
   * it): the worker's must equal it, else the job fails `FILE_CHANGED`.
   */
  fingerprint: string;
}
/**
 * What an export's check holds the file against (`fin_probe::check_export`): the facts of the
 * render worker's report it reads, and no more (no free text the worker wrote).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportExpect".
 */
export interface ExportExpect {
  audioCodec: AudioCodec;
  /**
   * The file's size.
   */
  bytes: number;
  channels: number;
  /**
   * The video's duration, `frames / rate`.
   */
  duration: Rational;
  /**
   * The video's frames (samples, and frames presented).
   */
  frames: number;
  /**
   * The audio's sample rate and channels.
   */
  rate: number;
  /**
   * The audio samples presented after the priming and padding.
   */
  samples: number;
  /**
   * The encoded frame.
   */
  size: Size;
  videoCodec: VideoCodec;
}
/**
 * One page of `diagnostics.export`, oldest first. `next` is an opaque position: pass it as
 * the next request's `cursor`; absent on the last page. `redacted`: content fields (and the
 * blob references inside them) were removed, as for a caller that is not a person (5A
 * Decision 22); absent otherwise.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportPage".
 */
export interface ExportPage {
  lines: Envelope[];
  next?: string;
  redacted?: boolean;
}
/**
 * The export report (spec §9.3, Decision 20): the job's result, printed by `fin render`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ExportReport".
 */
export interface ExportReport {
  audio: ReportAudio;
  audioVersion: number;
  /**
   * `|sample_at(from) − from × 48000|`, at most 0.5.
   */
  avOffsetSamples: number;
  /**
   * BLAKE3 of the file, lowercase hex (the commit's idempotence check, Decision 16).
   */
  blake3: string;
  branch: string;
  bytes: number;
  digests: ReportDigests;
  /**
   * The video's duration, `frames / rate`.
   */
  duration: Rational;
  fellBack: FellBack[];
  file: ExportFile;
  frames: number;
  planSamples: PlanSample[];
  purpose: RenderPurpose;
  range: ReportRange;
  rate: Rational;
  renderVersion: number;
  rev: number;
  /**
   * The encoded frame.
   */
  size: Size;
  template: TemplateRef;
  /**
   * The text measurer's fingerprint, when captions were measured.
   */
  textEngine?: string;
  verify: ReportVerify;
  video: ReportVideo;
  /**
   * `EXPORT_ASPECT_FIT`, `LOUDNESS_TARGET_UNREACHABLE`, `EXPORT_QUALITY_LOW`, `LEVEL_RAISED`,
   * `SOURCE_OUT_OF_RANGE`, …
   */
  warnings: CoreError[];
}
/**
 * The audio track and the encoder that made it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReportAudio".
 */
export interface ReportAudio {
  bitrate: number;
  channels: number;
  codec: AudioCodec;
  encoder: string;
  loudness: ReportLoudness;
  /**
   * The encoder's priming samples, cut by the edit list.
   */
  priming: number;
  rate: number;
}
/**
 * The two-pass loudness of Decision 12: pass 1's measurement, the gain and limiter decided,
 * and pass 2's measurement after them.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReportLoudness".
 */
export interface ReportLoudness {
  after: LoudnessMeasured;
  before: LoudnessMeasured;
  /**
   * The ceiling the limiter holds, in dBTP: the template's `truePeak`, or 0 dBTP for a
   * target without one (a gain never clips); absent for `loudness: null` (no limiter).
   */
  ceiling?: number;
  gainDb: number;
  /**
   * The true-peak limiter ran.
   */
  limited: boolean;
  /**
   * The template's target; absent for `loudness: null` (measured and reported only).
   */
  target?: LoudnessTarget;
}
/**
 * A loudness measurement (`fin_audio::loudness::Measured`); levels that are minus infinity
 * (silence) are absent, never NaN.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LoudnessMeasured".
 */
export interface LoudnessMeasured {
  /**
   * Integrated loudness, LUFS.
   */
  integrated?: number;
  /**
   * Loudness range, LU.
   */
  range: number;
  /**
   * dBFS.
   */
  samplePeak?: number;
  /**
   * dBTP.
   */
  truePeak?: number;
}
/**
 * The integrated loudness target (−40…0 LUFS) and the true-peak ceiling (−9…0 dBTP); at least
 * one is given. Only a ceiling (the masters): no gain, the limiter runs only above it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LoudnessTarget".
 */
export interface LoudnessTarget {
  integrated?: number;
  truePeak?: number;
}
/**
 * The three digests of Decision 14, BLAKE3 lowercase hex.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReportDigests".
 */
export interface ReportDigests {
  /**
   * Over the post-limiter `f32` samples handed to the audio encoder.
   */
  mix: string;
  /**
   * Over the plan samples.
   */
  plan: string;
  /**
   * Over the NV12 planes handed to the encoder, in frame order.
   */
  render: string;
}
/**
 * One `ENCODER_HUNG` fallback (Decision 5): the render restarted from frame 0 on `to`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FellBack".
 */
export interface FellBack {
  code: string;
  from: string;
  to: string;
}
/**
 * The BLAKE3 of a frame plan at one time (plan 6A Decision 4): lowercase hex of the plan's
 * compact JSON, as `fin-core`'s eval corpus hashes it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanSample".
 */
export interface PlanSample {
  at: Rational;
  blake3: string;
}
/**
 * The range rendered, `[from, to)`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReportRange".
 */
export interface ReportRange {
  from: Rational;
  to: Rational;
}
/**
 * The template a render used, as the report names it: a first-party name bare, a pack's
 * `@<pub>/<pack>:<name>` with the pack beside it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateRef".
 */
export interface TemplateRef {
  name: string;
  pack?: TemplatePack;
  version: number;
}
/**
 * The content pack a template came from (Decision 2 as amended 2026-11-15).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplatePack".
 */
export interface TemplatePack {
  /**
   * `@<pub>/<pack>`.
   */
  id: string;
  /**
   * The installed pack's version.
   */
  version: string;
}
/**
 * The worker's verification of the file it wrote (Decision 15).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReportVerify".
 */
export interface ReportVerify {
  first: FrameQuality;
  /**
   * Video frames in the file (`N`).
   */
  frames: number;
  last: FrameQuality;
  /**
   * The decoded audio's integrated loudness minus pass 2's, LU; absent for silence.
   */
  loudnessLu?: number;
  /**
   * Audio samples the edit list presents.
   */
  samples: number;
}
/**
 * A decoded frame against the one sent to the encoder.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FrameQuality".
 */
export interface FrameQuality {
  /**
   * dB; absent when infinite (the frames are identical).
   */
  psnr?: number;
  ssim: number;
}
/**
 * The video track and the encoder that made it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReportVideo".
 */
export interface ReportVideo {
  /**
   * The target bitrate, bit/s.
   */
  bitrate: number;
  class: VendorClass;
  codec: VideoCodec;
  /**
   * The `fin_media::backend` name of the encoder that wrote the file.
   */
  encoder: string;
  hw: boolean;
  /**
   * H.264 only: the `level_idc` the file signals (10 × the level: 42 is 4.2), the smallest
   * its measured stream fits and at least the template's derived one (6E Task 35;
   * `LEVEL_RAISED` among the warnings when above it).
   */
  level?: number;
  profile: Profile;
  qualified?: QualityWorst;
}
/**
 * A feed's colour: always Rec.709 primaries, sRGB-encoded, full range (Decision 13).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FeedColour".
 */
export interface FeedColour {
  primaries: Primaries;
  range: Range;
  transfer: Transfer;
}
/**
 * The GPU a feed is computed on (module docs): the adapter's backend, name and PCI ids,
 * whether it is a CPU adapter, and its driver's identity. Software adapters (lavapipe, WARP)
 * have one too.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FeedGpu".
 */
export interface FeedGpu {
  backend: string;
  device: number;
  /**
   * 16 lower-case hex digits: the compositor's driver identity, or for an adapter without
   * driver strings the digest of its backend, name and OS build (module docs).
   */
  driverId: string;
  /**
   * The adapter's name as the backend reports it.
   */
  name: string;
  software: boolean;
  vendor: number;
}
/**
 * `feed.json` (module docs of [`crate::frames`]): the facts of a feed a reader needs.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FeedMeta".
 */
export interface FeedMeta {
  /**
   * Frames in every chunk but the last.
   */
  chunkFrames: number;
  colour: FeedColour;
  decoder: DecoderUsed;
  format: FeedFormat;
  frames: number;
  gpu: FeedGpu;
  height: number;
  /**
   * Requested times not shown from inside the video ([`crate::frames::out_of_range`]).
   */
  outOfRange: number;
  /**
   * The source's rotation, applied to every frame (frames are upright).
   */
  rotationApplied: Rotation;
  toneMapped?: ToneMapped;
  /**
   * [`FEED_VERSION`].
   */
  version: number;
  width: number;
}
/**
 * The host's answer to an export (Decision 6): its files as placed, in the plugin's order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileExported".
 */
export interface FileExported {
  files: FilePlaced[];
}
/**
 * One file of an export, as placed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FilePlaced".
 */
export interface FilePlaced {
  bytes: number;
  mediaType: string;
  /**
   * Its name in `out/`, as the plugin declared it.
   */
  name: string;
  /**
   * Where it lies now: `<name>`, or `<stem>-<n>.<ext>` when that name was taken.
   */
  placed: FilePlacedAt;
}
/**
 * Where the host placed an export's file (Decision 6), as `fin_media::jobs::ExportFile` names
 * an export's: inside the project folder by its project-relative `path` (`/`-separated),
 * outside it (a person's `--out`) by its file `name` only, never a path.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FilePlacedAt".
 */
export interface FilePlacedAt {
  external: boolean;
  /**
   * The file name, when `external`.
   */
  name?: string;
  /**
   * The project-relative path, when not `external`.
   */
  path?: string;
}
/**
 * The file the host staged in this job's `in/` before the process started.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileInput".
 */
export interface FileInput {
  /**
   * BLAKE3 of its bytes as staged, 64 lower-case hex digits.
   */
  blake3: string;
  /**
   * Its size as staged, at most [`MAX_FILE_INPUT_BYTES`].
   */
  bytes: number;
  /**
   * Its type, a row of the host's table that the command `accepts`.
   */
  mediaType: string;
  /**
   * The file's name in `in/` ([`file_name_ok`]); its extension is `mediaType`'s.
   */
  name: string;
}
/**
 * One file an export wrote to its `out/`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileOutput".
 */
export interface FileOutput {
  /**
   * The file's size, as written through the SDK's declared-size writer.
   */
  bytes: number;
  /**
   * One of the command's `produces`.
   */
  mediaType: string;
  /**
   * A plain name in `out/` ([`file_name_ok`]) with an extension of `mediaType`.
   */
  name: string;
}
/**
 * What a publish target answered: data shown to the invoker (scrubbed for agents, M2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileReceipt".
 */
export interface FileReceipt {
  id?: string;
  message?: string;
  url?: string;
}
/**
 * A file under a handle: `path` relative to its root (the relative-path rule,
 * [`relative_path_ok`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileRef".
 */
export interface FileRef {
  handle: Handle;
  path: string;
}
/**
 * An import's transaction: fin-core ops, read and committed exactly as a command's
 * `CommandOut::Tx` (Decision 5).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileTx".
 */
export interface FileTx {
  /**
   * As `CommandOut::Tx.minSchemaVersion`.
   */
  minSchemaVersion?: number;
  ops: Op[];
  /**
   * As `CommandOut::Tx.schemaVersion`.
   */
  schemaVersion?: number;
}
/**
 * A `plugin.file` v1 job's params.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileRun".
 */
export interface FileRun {
  /**
   * The arguments, checked by the host against the command's `args` schema.
   */
  args: unknown;
  /**
   * The file command's name in the manifest (not the `plugin:<id>/` registry name).
   */
  command: string;
  direction: FileDirection;
  /**
   * Import and publish only.
   */
  input?: FileInput;
  /**
   * Import and export only.
   */
  snapshot?: FileSnapshot;
}
/**
 * The branch state the run reads, held by the host from submit to the job's end.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FileSnapshot".
 */
export interface FileSnapshot {
  branch: string;
  /**
   * The host's handle on the snapshot it held at submit (opaque to plugins, as
   * `CommandRun.snapshot`): every `project.snapshot` page of this job is that snapshot's.
   */
  held: string;
  project: string;
  rev: number;
}
/**
 * Which entries to read. Empty fields match everything.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Filter".
 */
export interface Filter {
  /**
   * Entries of these kinds.
   */
  kinds?: string[];
  /**
   * Only the newest `limit` matches (still oldest first).
   */
  limit?: number;
  /**
   * Entries whose `ctx.project` is this id (in any case).
   */
  project?: string;
  /**
   * Entries with `ts` ≥ this (ms since the epoch).
   */
  since?: number;
  /**
   * Entries with `ts` < this.
   */
  until?: number;
}
/**
 * A partition filter case, as exported.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FilterCase".
 */
export interface FilterCase {
  allowed: boolean;
  /**
   * `false` for a navigation that makes no request (`data:`, `blob:`): the filter never sees
   * it, so the navigation guard must refuse it.
   */
  filterSees: boolean;
  instancePackage: InstancePackage;
  requestUrl: string;
  resourceType: string;
}
/**
 * An instance's package: its id and tree hash (hex, as fin-registry stores it).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InstancePackage".
 */
export interface InstancePackage {
  id: string;
  treeHash: string;
}
/**
 * The first decoded picture.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FirstFrame".
 */
export interface FirstFrame {
  format: PixelFormat;
  height: number;
  width: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontCatalog".
 */
export interface FontCatalog {
  /**
   * `YYYY.MM.N`, e.g. `2026.11.1`.
   */
  catalogVersion: string;
  entries: CatalogEntry[];
  /**
   * Entry ids, in the order a text's uncovered scripts look for a fallback.
   */
  fallback: string[];
}
/**
 * A project font asset's file (`font:<assetId>`) and the SHA-256 its asset pins. Several assets
 * may pin one SHA: each is listed, and the worker tries them in order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFileRef".
 */
export interface FontFileRef {
  input: InputName;
  sha256: string;
}
/**
 * One font file. `entry` and `style` name its catalog style, when the catalog lists it;
 * `keys` are the font keys (`<family>|<weight>|<normal|italic>`) open projects pin it as;
 * `cache` its state in the font cache.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontFileStatus".
 */
export interface FontFileStatus {
  cache: FileState;
  entry?: string;
  family: string;
  italic: boolean;
  keys: string[];
  sha256: string;
  size: number;
  style?: string;
  weight: number;
}
/**
 * `fonts.plan`: the `font.pin` ops a client prepends to its tx, and notes about faces or
 * scripts the catalog cannot pin (`FONT_NOT_IN_CATALOG`), which never fail the plan.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontsPlan".
 */
export interface FontsPlan {
  notes: CoreError[];
  ops: Op[];
}
/**
 * `fonts.status`: every catalog file's state in this server, then the files pinned by open
 * projects that the catalog does not list (font assets, files of another catalog).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FontsStatus".
 */
export interface FontsStatus {
  /**
   * Background fetching is on (`fonts.autoFetch`, and `FIN_FONTS_OFFLINE` unset).
   */
  autoFetch: boolean;
  catalogVersion: string;
  /**
   * The font cache or the catalog could not be used (`FONTS_DAMAGED`): nothing is
   * fetched, and only font assets measure.
   */
  damaged: {
    /**
     * The class the server stamped from its catalogue row (#323 Task 3b), kept from the frame
     * so `fin` can exit by it for a code it does not know; its own row wins for a known one.
     * An open string: a class name this reader does not know reads as `internal`.
     */
    class?: string;
    code: string;
    /**
     * An object (arch §19; the output conventions type it so, #571).
     */
    details: {
      [k: string]: unknown;
    };
    fix?: string;
    message: string;
  };
  files: FontFileStatus[];
}
/**
 * A format template (spec §9.2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FormatTemplate".
 */
export interface FormatTemplate {
  audio: AudioSpec;
  container: Container;
  /**
   * `null`: no gain, no limiter; the loudness is measured and reported. The key must be
   * present ([`parse`] refuses a template without it), so a pack author cannot drop the
   * loudness contract by omission.
   */
  loudness?: LoudnessTarget | null;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`; a first-party name is bare, a pack's is addressed
   * `@<pub>/<pack>:<name>` (Task 2b).
   */
  name: string;
  /**
   * A caption safe-zone name: a pack template's from the catalogue
   * (`fin_core::captions::presets::safe_zones`), a first-party one a frozen v1 zone.
   */
  safeZone?: string;
  /**
   * 1–120 characters, no control characters.
   */
  title: string;
  /**
   * ≥ 1.
   */
  version: number;
  video: VideoSpec;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VideoSpec".
 */
export interface VideoSpec {
  /**
   * Parsed: H.264, AV1, HEVC; produced: H.264 and AV1 (HEVC only with the codec plugin).
   */
  codec: VideoCodec;
  /**
   * Which class of encoder may take the export (6E Task 32, OD4); absent is `auto`, and
   * `auto` is left out when written so a template without it keeps its bytes.
   */
  encoder?: EncoderChoice;
  gop: GopRule;
  /**
   * The encoder's speed preset where it has one (SVT-AV1: 0–13; `av1-web` runs at 8).
   */
  preset?: number;
  profile: Profile;
  rc: RcRule;
  size: SizeRule;
}
/**
 * A keyframe every `secondsMilli / 1000` s (0.1–10 s); GOPs are always closed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GopRule".
 */
export interface GopRule {
  closed: boolean;
  secondsMilli: number;
}
/**
 * The layers of one timeline at `t`, bottom first.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramePlan".
 */
export interface FramePlan {
  /**
   * Bottom first: tracks in compositing order, items in time order within a track (a
   * transition's outgoing item before its incoming one).
   */
  layers: Layer[];
  /**
   * The track mattes of the evaluated timeline (arch D47): per track a mask list reads,
   * its layers at `t` over transparent (a hidden track's too), bottom first. A nested
   * instance's are its [`NestedPlan::mattes`]. Absent when no layer reads one.
   */
  mattes?: {
    [k: string]: Layer[];
  };
  resolution: Resolution;
  t: Rational;
  /**
   * The text engine (`TextMeasurer::fingerprint`) that produced the plan's caption layouts;
   * absent when no caption was measured.
   */
  textEngine?: string;
  timeline: string;
}
/**
 * One item drawn at the plan's time. `local` is the time from the item's start: negative for
 * a transition's incoming item before its cut, past `duration` for the outgoing one after it.
 * An adjustment layer carries effects only (its transform and crop are the defaults); a
 * nested item is a group layer whose `children` are its timeline's layers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Layer".
 */
export interface Layer {
  blend: BlendMode;
  caption?: CaptionPlan;
  /**
   * A nested item's layers, bottom first.
   */
  children?: Layer[];
  crop: PlanCrop;
  /**
   * Enabled effects, in order.
   */
  effects?: EffectPlan[];
  /**
   * How the source's display size is fitted to the frame (the base box); absent (and read
   * as `contain`) in plans of items without a fit, so their hashes keep their bytes.
   */
  fit?: Fit;
  /**
   * How a clip's source time is sampled (plan 6D Decision 26): `blend` mixes the two frames
   * around it. Set for clips only; absent (and read as `none`) otherwise, so plans without
   * it keep their bytes.
   */
  frameBlend?: FrameBlend;
  graphic?: GraphicPlan;
  item: string;
  kind: ItemKind;
  local: Rational;
  mask?: MaskPlan;
  /**
   * The enabled entries of the item's mask list, in order, folded after `mask` (arch D47);
   * absent when there are none, so plans without them keep their bytes.
   */
  masks?: MaskLayerPlan[];
  /**
   * A nested item's timeline, time and frame size.
   */
  nested?: NestedPlan;
  opacity: number;
  /**
   * The asset and its time: a clip's source time (through speed), an image's 0, a
   * graphic's template time.
   */
  source?: SourceRef;
  track: string;
  transform: PlanTransform;
  transition?: TransitionState;
}
/**
 * A layer's crop, resolved at the plan's time: fractions of the item's size cut from each
 * side, each in `[0, 1]`, every field present.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanCrop".
 */
export interface PlanCrop {
  bottom: number;
  left: number;
  right: number;
  top: number;
}
/**
 * A graphic's template, its template time (`sourceIn` + the time from the item's start, held
 * at 0) and its slot values.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GraphicPlan".
 */
export interface GraphicPlan {
  asset: string;
  slots?: {
    [k: string]: PlanValue;
  };
  time: Rational;
}
/**
 * The mask with its values resolved and the time its matte is read at.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskPlan".
 */
export interface MaskPlan {
  /**
   * The choke in timeline px, −1000…1000: a **positive** choke shrinks (erodes) the mask's
   * edge by that much, a **negative** one grows (dilates) it by `|choke|` (owner,
   * 2026-11-15, as After Effects' Mask Expansion and Resolve's Shrink/Grow). The edge is
   * moved first, then feathered, then inverted.
   */
  choke: number;
  /**
   * The feather in timeline px, at least 0: a Gaussian of `σ = feather / 3` centred on the
   * (choked) edge.
   */
  feather: number;
  invert: boolean;
  /**
   * The `matte` asset whose luma is the mask's alpha (sub-project 6 spec §11.3).
   */
  matte: string;
  /**
   * **The matte time** (plan 6D Decision 9): the time on the matte's own sample table its
   * frame is read at, by the nearest-frame rule (`frame_at`). Per layer kind: a **`clip`**
   * reads it at its source time (`source.time`: a producer writes one matte frame per
   * source frame, so a speed change or a slip follows the source); **every other kind**
   * (`image`, `caption`, `graphic`, `nested`, `adjustment`) at its `local` time (an image's
   * source time is always 0 and a graphic's is its template time, neither of which a
   * producer's frames follow). The engine reads it from the plan, never choosing itself.
   */
  time: Rational;
}
/**
 * One enabled mask list entry at the plan's time.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MaskLayerPlan".
 */
export interface MaskLayerPlan {
  /**
   * Timeline px, −1000…1000 (as [`super::MaskPlan::choke`]).
   */
  choke: number;
  /**
   * Timeline px, at least 0 (as [`super::MaskPlan::feather`]).
   */
  feather: number;
  id: string;
  invert: boolean;
  mode: MaskMode;
  source: MaskSourcePlan;
}
/**
 * The nested timeline of a group layer, the time evaluated on it (`sourceIn + local`), its
 * frame size, and the track mattes of this instance (as [`FramePlan::mattes`], at this
 * instance's time and resolution: two instances of one timeline never share them).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NestedPlan".
 */
export interface NestedPlan {
  mattes?: {
    [k: string]: Layer[];
  };
  resolution: Resolution;
  time: Rational;
  timeline: string;
}
/**
 * An asset and the time to read from it, in seconds.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SourceRef".
 */
export interface SourceRef {
  asset: string;
  /**
   * A blended clip's source in-point, its `sourceIn` (plan 6D Decision 26, Owner question
   * 14): with `out`, the source range `[in, out)` its pair of frames stays inside while
   * `time` is in it. Written only when the layer's `frameBlend` is `blend`, so other plans
   * keep their bytes.
   */
  in?: Rational;
  /**
   * A blended clip's source out-point, `sourceIn + duration × speed` (plan 6D Decision 26,
   * owner amendment 2026-11-15): the end of the source range `in` starts. Written only
   * when the layer's `frameBlend` is `blend`, so other plans keep their bytes.
   */
  out?: Rational;
  time: Rational;
}
/**
 * A layer's transform, resolved at the plan's time: every field is present (the model's
 * `Transform` leaves defaults out).
 *
 * **The base box** (sub-project 6 spec §5.1): a source's display size (after its rotation and
 * pixel aspect; a proxy's is its original's) fitted to the timeline frame and centred, by the
 * layer's `fit` (`contain` by default; `cover`; `none` = 1 display px per frame px).
 * The item is that box with item-normalised coordinates 0…1; its `anchor` point is placed at
 * the frame centre plus `position`, and the item is scaled by `scale` and rotated `rotation`
 * degrees clockwise about it. The defaults leave the base box where it is. `crop` cuts
 * fractions of the base box from each side without moving the rest.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanTransform".
 */
export interface PlanTransform {
  /**
   * Item-normalised.
   *
   * @minItems 2
   * @maxItems 2
   */
  anchor: [number, number];
  /**
   * Pixels from the frame centre.
   *
   * @minItems 2
   * @maxItems 2
   */
  position: [number, number];
  /**
   * Degrees.
   */
  rotation: number;
  /**
   * @minItems 2
   * @maxItems 2
   */
  scale: [number, number];
}
/**
 * A layer inside a transition window `[cut − d/2, cut + d/2)`: `progress` runs 0 → 1 over it.
 *
 * **Looks** (sub-project 6 spec §4.3, §5.1): a dissolve as professional editors draw it. Both
 * sides are composited over the same backdrop (the frame below the lower of the two), each as
 * it would be with no transition, and the two composites are mixed by `1 − s` (outgoing) and
 * `s` (incoming), which always sum to 1, so opaque clips never dip. `s` is the curve's ease of
 * `progress`: `linear` is `p`; `equalPower` is, for video, the smoothstep ease `3p² − 2p³`
 * (true equal power, `√p`, is audio's only). `crossfade` mixes display-encoded values,
 * `dissolve` linear light. A pack's kind (arch D47, #314) carries its parameters, omitted when
 * empty; until 8H draws it, a compositor cuts at the window's midpoint and reports the layers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TransitionState".
 */
export interface TransitionState {
  curve: Curve;
  id: string;
  kind: TransitionKindName;
  params?: {
    [k: string]: ParamValue;
  };
  progress: number;
  role: Role;
}
/**
 * `media.frames` v1's params: the feed of `source` the cache knows as `key`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesParams".
 */
export interface FramesParams {
  /**
   * The branch whose head names the asset (`main` when absent). Host only.
   */
  branch?: string;
  /**
   * The chunks the host planned ([`FramesPlan::chunks`]): the job's items, one each. A rate
   * that ends before its planned count (at the video's end) leaves the last ones empty.
   */
  chunks: number;
  /**
   * The vendor class the host expects the original's decoder to have (part of the key).
   */
  decoderClass: VendorClass;
  /**
   * The original's display size (`MediaInfo.video.display`), which the feed's size comes
   * from ([`feed_size`]); the worker checks it against its source.
   */
  display: Size;
  format: FeedFormat;
  /**
   * The feed frames the host planned ([`sample_count`]); the items follow from it.
   */
  frames: number;
  /**
   * The GPU the host keyed the feed for; the worker fails `GPU_UNAVAILABLE {reason:
   * adapterChanged, actual}` before writing anything when its own differs.
   */
  gpu: FeedGpu;
  /**
   * [`frames_key`] of the fields above.
   */
  key: string;
  maxSide: number;
  /**
   * The chunks still to make (a retry after a crash); all of them when absent.
   */
  only?: string[];
  /**
   * The project that asked (host only).
   */
  projectId?: string;
  range?: FramesRange;
  sample: FramesSample;
  source: FramesSource;
}
/**
 * A span of source seconds `[start, end)` (rates only).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesRange".
 */
export interface FramesRange {
  end: Rational;
  start: Rational;
}
/**
 * The original a feed is made of: a project asset through the job's manifest.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesSource".
 */
export interface FramesSource {
  asset: string;
  /**
   * Its content fingerprint (the manifest's must be this, else `ASSET_CHANGED`).
   */
  fingerprint: string;
}
/**
 * What the plan answers: the params' planned fields and the job's items.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesPlan".
 */
export interface FramesPlan {
  chunks: number;
  decoder: string;
  decoderClass: VendorClass;
  format: FeedFormat;
  frames: number;
  height: number;
  items: string[];
  key: string;
  maxSide: number;
  width: number;
}
/**
 * What the host plans a `media.frames` job from: the request, the GPU identity of the
 * capability report, and the original's probe.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesPlanRequest".
 */
export interface FramesPlanRequest {
  decoders: string[];
  /**
   * `MediaInfo.video.display`, `.frames` and `MediaInfo.duration`.
   */
  display: Size;
  duration: Rational;
  fingerprint: string;
  /**
   * `rgb8` when absent.
   */
  format?: FeedFormat;
  gpu: FeedGpu;
  /**
   * [`DEFAULT_FEED_SIDE`] when absent.
   */
  maxSide?: number;
  range?: FramesRange;
  sample: FramesSample;
  /**
   * The original's video codec and the report's backends for it, in the order tried.
   */
  sourceCodec: VideoCodec;
  sourceFrames: number;
}
/**
 * What `media.frames` v1 answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "FramesResult".
 */
export interface FramesResult {
  chunks: number;
  decoder: DecoderUsed;
  frames: number;
  gpu: FeedGpu;
  height: number;
  key: string;
  /**
   * Requested times not shown from inside the video ([`crate::frames::out_of_range`]).
   */
  outOfRange: number;
  /**
   * An HDR source was tone-mapped to SDR.
   */
  toneMapped: boolean;
  width: number;
}
/**
 * A `generators` entry.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GeneratorContribution".
 */
export interface GeneratorContribution {
  /**
   * At most 4, each naming an `assetRef` parameter.
   */
  inputs?: AssetInput[];
  /**
   * The bare kind, `[a-z][A-Za-z0-9]{0,63}`; unique among the pack's shader kinds.
   */
  kind: string;
  /**
   * Its parameters, one `vec4f` slot each from byte 64 of binding 0, in this order.
   */
  params?: PackParam[];
  /**
   * At most 8, each `same` or `{"level": k}`; one `same` pass at `main` when absent.
   */
  passes?: StagePassContribution[];
  /**
   * `1`: stage ABI 1.
   */
  stageAbi: number;
  /**
   * At most 4 PNGs, 4,096² each and 64 MiB decoded in all.
   */
  textures?: StaticTexture[];
  /**
   * The package path of the WGSL module, written against `stage_abi_1.wgsl`.
   */
  wgsl: string;
}
/**
 * The GPU adapter frames were composited on (numeric ids, spec §21 decision 7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "GpuAdapter".
 */
export interface GpuAdapter {
  /**
   * The adapters the compositor enumerated (the backend sets read until one had a GPU, or
   * the pinned backend's).
   */
  adaptersSeen: number;
  backend: string;
  device: number;
  deviceType: string;
  /**
   * The driver's identity: 16 hex digits of a digest of its name and full version text, so
   * a driver update shows (the GPU shader cache's key, sp6 §26.7 answer 8) without the text.
   * An answer from before it has none.
   */
  driverId?: string;
  /**
   * The driver's major version, when its version text has a number (the text itself is
   * not kept).
   */
  driverMajor?: number;
  name: string;
  pick: AdapterPick;
  pinSource: AdapterPinSource;
  /**
   * Opened by identity: `FIN_GPU_ADAPTER` (`pinSource: env`) or the capability probe
   * (`probe`).
   */
  pinned: boolean;
  /**
   * A CPU adapter (lavapipe, WARP).
   */
  software: boolean;
  vendor: number;
}
/**
 * One handle a job may use (`PluginContext.handles`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HandleInfo".
 */
export interface HandleInfo {
  access: HandleAccess;
  kind: HandleKind;
}
/**
 * What the `library.hash` kind reports for one file; `hash` is `blake3:<hex>`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HashOutcome".
 */
export interface HashOutcome {
  code?: string | null;
  file: number;
  hash?: string | null;
  /**
   * As [`crate::probe::ProbeOutcome::state`]: `present`, or why there is no hash.
   */
  state: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Header".
 */
export interface Header {
  name: string;
  value: string;
}
/**
 * One response header.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HeaderRow".
 */
export interface HeaderRow {
  name: string;
  value: string;
}
/**
 * `hello` (Decisions 3, 8). A worker names its `family`, `kinds` and `warm`; a helper its
 * helper `kind` and `id`. `envelope` is [`crate::envelope_id`] (bundled processes must send
 * it; plugin processes may omit it); `selfSandbox` the profile applied (Decision 9a).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Hello".
 */
export interface Hello {
  envelope?: string;
  family?: string;
  /**
   * A helper's id (helpers only).
   */
  id?: string;
  kind?: HelperKind;
  kinds?: KindVersion[];
  /**
   * The protocol minor ([`crate::MINOR`]).
   */
  minor: number;
  pid: number;
  /**
   * The plugin protocol a plugin process speaks (arch D46; plugin processes only, which
   * the host refuses without it).
   */
  plugin?: HelloPlugin;
  role: HelloRole;
  selfSandbox?: string;
  /**
   * The protocol major ([`crate::PROTOCOL`]).
   */
  v: number;
  warm?: boolean;
}
/**
 * A kind at a version that a worker serves.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KindVersion".
 */
export interface KindVersion {
  kind: string;
  version: number;
}
/**
 * `hello.plugin`: the plugin protocol a plugin process speaks.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HelloPlugin".
 */
export interface HelloPlugin {
  /**
   * `major.minor` ([`PLUGIN_PROTOCOL`]).
   */
  protocol: string;
}
/**
 * A helper started beside the worker: its id, kind and the names of the files it sees.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HelperGrant".
 */
export interface HelperGrant {
  files?: string[];
  id: string;
  kind: HelperKind;
}
/**
 * `history.log`: the branch's head rev and a window of its records, oldest first (review
 * batch L; `fin log` summarises them).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HistoryLog".
 */
export interface HistoryLog {
  /**
   * The branch's generation, read with `head` (#688: `fin log` marks the read cursor at it).
   */
  generation: Generation;
  head: number;
  records: CommittedTx[];
}
/**
 * The answer of a history operation ([`Store::undo`](crate::Store::undo),
 * [`Store::redo`](crate::Store::redo)): the records it committed, in order (or planned and
 * rolled back, `dry_run`; a retry of a committed operation answers with its records,
 * `dry_run` false), and what they act on: the units an undo undoes, the undo a redo
 * reverses, or the merge group a revert reverts. `no_op`: why a cherry-pick or revert
 * committed nothing (`ALREADY_PRESENT`: the target holds the record's origin root;
 * `ALREADY_REVERTED`: the merge group's effect is gone there); absent otherwise.
 * `origins`: the txIds the operation acted on, each with the records its `origin` chain
 * leads to (a copy of a copy), first seen first: an undo's units, a cherry-pick's origin, a
 * reverted group's records; empty (and omitted) for a redo and for nothing done (7A
 * Decision 27).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HistoryResult".
 */
export interface HistoryResult {
  committed: CommittedTx[];
  dryRun: boolean;
  noOp?: string;
  origins?: string[];
  /**
   * Where the record put each item back that a ripple restore or move placed (owner
   * decision 2026-11-09; `fin_core::rebase::placement`): `clean`, or `relocated` with where
   * and why. Always in the answer (the generated type marks it optional, as `origins`); a
   * retry answers with what the record stored.
   */
  placements?: Placement[];
  undone: string[];
}
/**
 * The placement of one item an undo, redo or copy put back (module docs): which op of which
 * record, the item, the outcome, and for a relocation where it landed and why.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Placement".
 */
export interface Placement {
  causes?: Cause[];
  item: string;
  landed?: Landed;
  opIndex: number;
  outcome: PlacementOutcome;
  txId: string;
}
/**
 * Where a relocated item landed: its track and start, the start as a whole frame of its
 * timeline (when it is one), and its neighbours there.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Landed".
 */
export interface Landed {
  after?: string;
  at: Rational;
  before?: string;
  frame?: number;
  track: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookFin".
 */
export interface HookFin {
  /**
   * The `plan`-scoped credential 7F mints for the call (read-only).
   */
  credential: string;
  endpoint: FinEndpoint;
}
/**
 * A hook command (spec §8.10; plan 7C Decision 7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookInput".
 */
export interface HookInput {
  /**
   * Present only when the hook declares `fin`: its credential file and the endpoint. Without
   * it the hook has no network and no credential.
   */
  fin?: HookFin;
  home: string;
  /**
   * The hook's own file.
   */
  hookFile: string;
  /**
   * Read-only. Absent for a server-scoped event (no project): the hook reads no project.
   */
  projectDir?: string;
  serverData: string;
  /**
   * The hook's time limit (`Limits.wall_ms`): the launcher ends the whole tree when it passes
   * (on Windows also the backstop for a Node process stuck on piped stdio, Decision 25).
   */
  timeoutMs?: number;
  /**
   * A private temporary directory, the only write root.
   */
  tmp: string;
  toolchains?: string[];
}
/**
 * The project an event belongs to, as a command hook reads it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookProject".
 */
export interface HookProject {
  /**
   * The project folder (read-only to the hook). The host always sends it to a command hook
   * (one whose project is not open on the server does not run); never to a plugin
   * ([`PluginHookProject`]).
   */
  dir?: string;
  id: string;
}
/**
 * What a command hook reads: one JSON line on stdin, then EOF (Decision 9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookRequest".
 */
export interface HookRequest {
  event: HookEvent;
  /**
   * The event's payload (over 1 MiB: `{payloadOmitted: true, bytes}`).
   */
  payload: unknown;
  /**
   * Absent for a server-scoped event (a call or a job that names no project): only the
   * managed, user and plugin layers run for it.
   */
  project?: HookProject;
  /**
   * Absent for events outside a session (`JobDone` of a job, a person's merge, `UserPrompt`
   * before `agent.session.start` opens the session).
   */
  session?: HookSession;
  /**
   * [`HOOK_PROTOCOL_VERSION`].
   */
  v: number;
}
/**
 * The session an event belongs to.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookSession".
 */
export interface HookSession {
  harness: HookHarness;
  id: string;
  mode: HookMode;
  /**
   * The session's role name.
   */
  role: string;
  /**
   * The branch the session's root works on, when it has one.
   */
  rootBranch?: string;
}
/**
 * A `plugin.hook` v1 job's params: the manifest handler to call with the request.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HookRun".
 */
export interface HookRun {
  handler: string;
  request: PluginHookRequest;
}
/**
 * What a plugin handler reads (a [`HookRun`]'s request): [`HookRequest`] whose project is a
 * [`PluginHookProject`], without the folder (#439).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginHookRequest".
 */
export interface PluginHookRequest {
  event: HookEvent;
  /**
   * The event's payload (over the job envelope's limit: `{payloadOmitted: true, bytes}`).
   */
  payload: unknown;
  /**
   * As [`HookRequest::project`], without its folder.
   */
  project?: PluginHookProject;
  /**
   * As [`HookRequest::session`].
   */
  session?: HookSession;
  /**
   * [`HOOK_PROTOCOL_VERSION`].
   */
  v: number;
}
/**
 * The project an event belongs to, as a plugin handler reads it: its id, never its folder
 * (#439). An older host's `dir` is ignored.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginHookProject".
 */
export interface PluginHookProject {
  id: string;
}
/**
 * A host-session filter case, as exported.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HostFilterCase".
 */
export interface HostFilterCase {
  allowed: boolean;
  finisherdOrigin: string;
  requestUrl: string;
  resourceType: string;
}
/**
 * `start`: the job, its limits, its mapped files, its helpers and directories.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Start".
 */
export interface Start {
  /**
   * Whether `diag` messages are forwarded (Decision 7).
   */
  diagnostics?: boolean;
  dirs: Dirs;
  files?: FileGrant[];
  helpers?: HelperGrant[];
  job: StartJob;
  limits: Limits;
}
/**
 * The job a `start` runs.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StartJob".
 */
export interface StartJob {
  /**
   * 1 on the first attempt.
   */
  attempt: number;
  /**
   * The last checkpoint (resumable kinds).
   */
  checkpoint?: unknown;
  /**
   * What the kind's `prepare` hook returned (Decision 40).
   */
  extra?: unknown;
  id: string;
  kind: string;
  kindVersion: number;
  params: unknown;
}
/**
 * The limits a process runs under.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Limits".
 */
export interface Limits {
  /**
   * The `alive` interval (5 s).
   */
  aliveMs: number;
  /**
   * The job's group memory limit (Decision 20), informative: the host enforces it.
   */
  memoryBytes?: number;
  /**
   * The read budget ([`crate::ReadBudget`]).
   */
  readBytesPerSec?: number;
}
/**
 * An error a worker, a helper or a host call answers: `{code, message, details, retry}`.
 * In a `reply`, `retry` is absent (it reads as `never`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobError".
 */
export interface JobError {
  code: string;
  details?: unknown;
  message: string;
  retry?: Retry;
}
/**
 * An origin case, as exported.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HostOriginCase".
 */
export interface HostOriginCase {
  accepted: boolean;
  finisherdOrigin: string;
}
/**
 * An HTTPS request to one of the plugin's approved `net` origins.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "HttpRequest".
 */
export interface HttpRequest {
  /**
   * Before base64, at most the host's request-body cap (768,000 bytes on finisherd; a larger
   * body is `EGRESS_TOO_LARGE`).
   */
  bodyB64?: string;
  headers?: Header[];
  method: HttpMethod;
  /**
   * An `https://` URL.
   */
  url: string;
}
/**
 * Why this host would refuse a package: exactly `PLUGIN_HOST_API`'s details.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Incompatible".
 */
export interface Incompatible {
  /**
   * This host's API version.
   */
  host: string;
  /**
   * The required feature ids this host lacks, sorted; omitted when none.
   */
  missing?: string[];
  /**
   * The package's `hostApi` range: the host API it wants.
   */
  wanted: string;
}
/**
 * `in/inputs.local.json` (module docs): each name's place where the worker runs.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InputBinding".
 */
export interface InputBinding {
  inputs: {
    [k: string]: Bound;
  };
  /**
   * [`BINDING_VERSION`].
   */
  version: number;
}
/**
 * What a file input must be.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InputIdentity".
 */
export interface InputIdentity {
  /**
   * The whole file's BLAKE3 (`blake3:<hex>`), once the asset is hashed (schema 9).
   */
  contentHash?: string;
  /**
   * The asset's fingerprint in the model.
   */
  fingerprint: string;
  size?: number;
}
/**
 * What a person approves: made by [`super::make_plan`], kept in `staging/<planId>/plan.json`
 * beside the staged tree, committed by [`crate::store::Store::commit`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InstallPlan".
 */
export interface InstallPlan {
  action: PlanAction;
  /**
   * "Agents may call this plugin unasked" (8J Task 2): present when the new version holds
   * `net` or `secrets`. Not part of the digest.
   */
  agentAccess?: AgentAccess;
  /**
   * What the package's roles, saved prompts and skills say and let an agent do (8J Task 14),
   * with the text diff of every agent-facing file on an update. Absent when the package
   * contributes none and an update removes none. Part of the digest.
   */
  agentContent?: AgentContent;
  /**
   * The package contributes agent-facing content (spec §4.2): an update of it never
   * installs without a person's approval (§5.3).
   */
  agentFacing?: boolean;
  /**
   * The package contributes behaviour-changing content (fc §4.7 rule 1: profiles,
   * suggestions, ui.keymaps, qaProfiles, workflows): an update of it never installs
   * without a person's approval, as for [`Self::agent_facing`].
   */
  behaviourChanging?: boolean;
  /**
   * Unpacked bytes.
   */
  bytes: number;
  diff: PermissionDiff;
  /**
   * BLAKE3 (hex) of the plan's canonical JSON with `digest` empty ([`super::plan_digest`]):
   * it binds the permissions, risks, licence and the staged tree hash.
   */
  digest: string;
  /**
   * Unix ms.
   */
  expiresAt: number;
  /**
   * The installed version an update or downgrade replaces.
   */
  from?: string;
  licence: PlanLicence;
  models?: PlanModel[];
  /**
   * Every permission of the new version with its risk, in manifest order.
   */
  permissions: PlannedPermission[];
  planId: string;
  plugin: PlanPlugin;
  registryStaleDays?: number;
  risk: Risk;
  source: PlanSource;
  /**
   * The signed target's SHA-256, for registry plans.
   */
  targetSha256?: string;
  /**
   * `package::tree_hash` of the staged tree; re-checked at commit.
   */
  treeHash: string;
  /**
   * `thirdPartyCode` first when present (spec §3.1), then the others.
   */
  warnings?: PlanWarning[];
  /**
   * Workflows added, changed or removed compared with the installed version (fc §3.9,
   * §4.7): absent when there is no workflow difference.
   */
  workflowDiff?: WorkflowDiff;
}
/**
 * What an update changes in a plugin's grants. Order inside lists never matters.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PermissionDiff".
 */
export interface PermissionDiff {
  /**
   * Permissions whose key the old set did not have.
   */
  added: Permission[];
  /**
   * Keys the new set no longer has.
   */
  removed: Permission[];
  /**
   * The overall risk rose, or a kept permission's risk rose through a combination.
   */
  riskUp: boolean;
  /**
   * Permissions of one key where the new one grants more.
   */
  widened: Widening[];
}
/**
 * One permission an update widens: the same `perm`, granting more.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Widening".
 */
export interface Widening {
  from: Permission;
  to: Permission;
}
/**
 * The manifest's licence, and its codec backends' own (plan 8H Task 27). `class` is the
 * manifest's, raised to `copyleft` when a backend's licence is held to the copyleft rules
 * (`fin_plugin_api::licence::codec_needs_copyleft_rules`), so approving needs the copyleft
 * acknowledgement.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanLicence".
 */
export interface PlanLicence {
  /**
   * Each codec backend's licence, in manifest order; absent when there is none.
   */
  backends?: PlanBackendLicence[];
  class: LicenceClass;
  spdx: string;
}
/**
 * A codec backend's licence, classed by its worst term (`classify_worst`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanBackendLicence".
 */
export interface PlanBackendLicence {
  class: LicenceClass;
  id: string;
  spdx: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanModel".
 */
export interface PlanModel {
  attribution?: string;
  bytes: number;
  id: string;
  licence: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlannedPermission".
 */
export interface PlannedPermission {
  permission: Permission;
  /**
   * Within the whole set (combinations count, spec §4.3).
   */
  risk: Risk;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanPlugin".
 */
export interface PlanPlugin {
  /**
   * The id's name until manifests carry a display name.
   */
  displayName: string;
  id: string;
  kind: PluginKind;
  /**
   * The manifest's publisher name (shown to people, never journaled).
   */
  publisher: string;
  version: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanSource".
 */
export interface PlanSource {
  kind: SourceKind;
  registryId?: string;
  /**
   * The pinned root (SHA-256) of the registry a plan with a copyleft codec backend came
   * from (plan 8H Task 27): the commit installs only while that same registry is added under
   * `registryId`, not one removed since or another added under the id. Absent otherwise.
   */
  registryRootSha256?: string;
}
/**
 * A warning shown with the plan: `thirdPartyCode {confined}`, `yanked`, `advisory` (from the
 * registry), `lookalikeId {similar}`, `copyleft {spdx, class, backends?}` (`backends`: the codec
 * backends held to the copyleft rules, each `{id, spdx, class}`, 8H Task 27), `licenceUnknown {spdx}`,
 * `modelLicence {model, license}` (a model off pl §18.2's list),
 * `registryStale {days}`, `commandsRemoved {names}` (a command spelling the installed version
 * runs that the planned one neither names nor lists as an alias, #550), `commandsRetired
 * {names}` (one the planned version lists as a retired alias: it stops running), `previewApi
 * {kinds}` (the preview contribution kinds it contributes, which the host may change in a
 * minor, fc §3.14), `lowContrast {theme, roles, pairs}` (a theme whose resolved tokens fall
 * below WCAG AA, fc §5.6; `pairs` lists each failing `{role, against, ratio, required}`),
 * `uiOnlySole {command}` (a `ui`-only command when the manifest exposes no
 * analyzer, slot or agent-callable read command, fc §5.15), `blockingHooks {handlers}` (each
 * handler that can refuse an action, `[{event, handler, onTimeout}]`, with the policy a failure
 * follows: `block` or `allow`, fc §4.6, §9) and `addsAgentContext {events}` (the events whose
 * handlers may answer `context`, which the host puts in front of an agent, fc §6.3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlanWarning".
 */
export interface PlanWarning {
  code: string;
  details?: {
    [k: string]: unknown;
  };
}
/**
 * Workflows added, changed or removed compared with the installed version (fc §3.9, §4.7;
 * plan 8L Task 11): each list holds sorted workflow names, and `installed_unknown` is true when
 * the installed manifest could not be read to compare against (fail closed).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowDiff".
 */
export interface WorkflowDiff {
  added?: string[];
  changed?: string[];
  /**
   * True when the installed manifest could not be read to compare workflows (fail closed:
   * holds auto-update and warns in the rendered plan).
   */
  installedUnknown?: boolean;
  removed?: string[];
}
/**
 * The installed version a plan is made against (from `control.db` in `finisherd`), and what a
 * commit returns.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "InstalledPlugin".
 */
export interface InstalledPlugin {
  /**
   * The installed version's command spellings that run today, its current names and live
   * aliases (#550), bare (`tidy`, not `plugin:<id>/tidy`): a plan's `commandsRemoved` names
   * those the planned version lacks and `commandsRetired` those it retires. Empty in what a commit
   * returns.
   */
  commands?: string[];
  /**
   * Whether the commit that returned it created its store directory: `false` when a
   * verified copy of the same tree was already there (a reinstall, a refill, a tree kept
   * for a pin), which a rollback of that commit must leave. `false` outside a commit.
   */
  created?: boolean;
  /**
   * The package directory, relative to `<server-data>/plugins` (`/`-separated).
   */
  dir: string;
  id: string;
  kind: PluginKind;
  /**
   * The granted permissions.
   */
  permissions?: Permission[];
  registryId?: string;
  source: SourceKind;
  targetSha256?: string;
  treeHash: string;
  version: string;
}
/**
 * One violation, shaped as an error `{code, message, details}`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Invalid".
 */
export interface Invalid {
  code: string;
  details: {
    [k: string]: unknown;
  };
  message: string;
}
/**
 * A failed item of a batch job (`itemErrors`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ItemError".
 */
export interface ItemError {
  error: JobError;
  item: string;
}
/**
 * `openGroup`'s spec.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobGroupSpec".
 */
export interface JobGroupSpec {
  label: string;
  /**
   * The group's memory limit: the sum of its processes (Decision 20).
   */
  memoryBytes?: number;
  qos?: "normal" | "utility" | "background";
}
/**
 * What this host can enforce.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostCaps".
 */
export interface JobHostCaps {
  /**
   * Group memory limits are enforced by the kernel (cgroup `memory.max` or a Job).
   */
  cgroupMemory: boolean;
  killTree: JobHostKillTree;
  /**
   * Per-process limits are enforced (leaf Jobs or leaf cgroups).
   */
  leafLimits: boolean;
  /**
   * Warm workers can be granted per job (plan 7C Task 12): warm kinds run warm under an
   * enforced profile only then.
   */
  perJobGrants: boolean;
  /**
   * What each sandbox profile gets (plan 7C Decision 4).
   */
  profiles: JobHostProfiles;
  /**
   * The spawner's name (`none` unsandboxed).
   */
  sandbox: string;
  /**
   * Every profile is enforced.
   */
  sandboxed: boolean;
  watchdog: boolean;
}
/**
 * [`JobHostProfileState`] per profile.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostProfiles".
 */
export interface JobHostProfiles {
  plugin: JobHostProfileState;
  worker: JobHostProfileState;
}
/**
 * `progress`. The runtime fills `job` ([`crate::worker::JobCtx::progress`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Progress".
 */
export interface Progress {
  done: number;
  job: string;
  phase?: string;
  total?: number;
  unit: ProgressUnit;
}
/**
 * `JobHost.start`'s options. Timers in milliseconds; unset ones take the defaults.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostOptions".
 */
export interface JobHostOptions {
  /**
   * Where `{ bundled }` programs resolve: the directory of `workersBinaryPath()`.
   */
  binaryDir: string;
  /**
   * Delegated cgroups where they are ours (Linux; default `auto`).
   */
  cgroups?: JobHostCgroups;
  /**
   * Events waiting for the JS thread before the host's readers wait too (default 1,024).
   */
  eventQueue?: number;
  /**
   * The summed JSON bytes of those events (default 16 MiB; one larger event still goes
   * alone). `exit`, `spawned` and `groupEmpty` are not counted: a process has one of each.
   */
  eventQueueBytes?: number;
  /**
   * `<server-data>`: the sandbox spawner places each process's grants against it (plan 7C
   * Task 7). Without it, a profile that is enforced on this host refuses every spawn.
   */
  serverData?: string;
  timing?: JobHostTiming;
  /**
   * The Unix host watchdog (default on; ignored on Windows).
   */
  watchdog?: boolean;
}
/**
 * The host's timers in milliseconds; unset ones take the defaults.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobHostTiming".
 */
export interface JobHostTiming {
  exitDrainMs?: number;
  helloMs?: number;
  hungMs?: number;
  killWaitMs?: number;
  rssSampleMs?: number;
}
/**
 * One input of a job.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobInput".
 */
export interface JobInput {
  /**
   * What the file must be, for the two file sources.
   */
  identity?: InputIdentity;
  kind: InputKind;
  name: InputName;
  source: InputSource;
}
/**
 * `in/inputs.json` (module docs).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobInputs".
 */
export interface JobInputs {
  /**
   * Once each, in name order.
   */
  inputs: JobInput[];
  /**
   * [`INPUTS_VERSION`].
   */
  version: number;
}
/**
 * A group memory rule (Decision 20).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobMemoryRule".
 */
export interface JobMemoryRule {
  capMiB?: number;
  fixedMiB?: number;
  ramFraction?: number;
}
/**
 * A plugin job's rights: invoker ∩ grants (Decision 8), with the authority they run under
 * (class + `rights_hash` + `generation`, spec §3.3 and Decision 28).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobRights".
 */
export interface JobRights {
  /**
   * Set for an agent session: its branch subtree.
   */
  branch?: RightsBranch;
  /**
   * The principal class of the process key (spec §3.3): `person`, `agent:<root session>`,
   * `system`, or `<kind>:<id>` for any other invoker.
   */
  class: string;
  /**
   * The class's policy generation when the rights were computed (spec §3.3): it increments
   * when a credential of the class is narrowed or revoked or its agent session tree changes.
   */
  generation: number;
  /**
   * The plugin's granted permissions at submit.
   */
  grants: Permission[];
  libraries: Reach;
  /**
   * The invoker the plugin acts for (audit and journal name `plugin:<id>@<version>` acting
   * for it).
   */
  principal: RightsPrincipal;
  projects: Reach;
  /**
   * The hash of the plugin-relevant rights above (class, scopes, projects, branch, libraries,
   * grants; not the principal, so callers of one class with identical rights share it): 32
   * lower-case hex characters, computed by the host (spec §3.3's authority key, Decision 28).
   */
  rightsHash: string;
  /**
   * The invoker's scopes that the plugin's grants map to.
   */
  scopes: PluginScope[];
}
/**
 * An agent session's branch reach (sub-project 7 §5.1): its root branch and, with `subtree`,
 * the branches beneath it (less its live children's).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RightsBranch".
 */
export interface RightsBranch {
  root: string;
  subtree: boolean;
}
/**
 * The invoking principal (sub-project 5's `{kind, id}`; the job's owner).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RightsPrincipal".
 */
export interface RightsPrincipal {
  id: string;
  kind: string;
}
/**
 * `in/snapshot.json` (plan 6A Decision 2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSnapshot".
 */
export interface JobSnapshot {
  branch: string;
  project: Project;
  rev: number;
}
/**
 * A path the process may use (for a sandbox's rules).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnGrant".
 */
export interface JobSpawnGrant {
  mode: FileMode;
  path: string;
}
/**
 * A helper's `{kind, id}`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnHelper".
 */
export interface JobSpawnHelper {
  id: string;
  kind: HelperKind;
}
/**
 * A request's process limits ([`crate::spawner::ProcessLimits`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnLimits".
 */
export interface JobSpawnLimits {
  openFiles?: number;
  processes?: number;
}
/**
 * One process to start. `env` is its whole environment: nothing else is inherited. `helper`
 * is required for a helper and refused for a worker.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSpawnRequest".
 */
export interface JobSpawnRequest {
  args?: string[];
  cwd: string;
  env?: {
    [k: string]: string;
  };
  family: string;
  grants?: JobSpawnGrant[];
  helper?: JobSpawnHelper;
  label?: string;
  /**
   * Limits the host applies whatever the spawner does (sp8b Decision 9).
   */
  limits?: JobSpawnLimits;
  profile?: JobSpawnProfile;
  program: JobSpawnProgram;
  qos?: "normal" | "utility" | "background";
  role: JobSpawnRole;
}
/**
 * `job.submit` (`jobs:submit`): one of the calling plugin's own kinds (in 8C, `plugin.analyze`
 * naming one of its own analyzers), owned by the invoker with invoker ∩ grants; at most
 * [`MAX_JOB_SUBMITS`] per job.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSubmit".
 */
export interface JobSubmit {
  kind: string;
  params: unknown;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobSubmitReply".
 */
export interface JobSubmitReply {
  /**
   * The new job's id.
   */
  job: string;
}
/**
 * `watch`'s argument: `stallMs` without `begin`, `item` or `progress`; `timeoutMs` from now.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JobWatch".
 */
export interface JobWatch {
  job: string;
  stallMs?: number;
  timeoutMs?: number;
}
/**
 * What the journal holds and whether it is writing (`fin diagnostics show`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "JournalStatus".
 */
export interface JournalStatus {
  blobBytes: number;
  /**
   * Blobs on disk and their bytes (they count against `maxMiB` too).
   */
  blobs: number;
  /**
   * The `j-*` files' bytes (blobs not included).
   */
  bytes: number;
  code?: string;
  /**
   * Entries dropped since the journal opened (`droppedTotal`).
   */
  droppedTotal: number;
  /**
   * The `j-*` files (`filesTotal`).
   */
  filesTotal: number;
  newestAt?: number;
  /**
   * The oldest entry's `ts` and the newest's (ms since the epoch): `oldestAt`, `newestAt`.
   */
  oldestAt?: number;
  /**
   * Entries not written since the journal opened because their project's flag was not
   * known (not open here): not drops, but a sign a caller forgot to open a project.
   */
  skippedUnknownProject?: number;
  state: JournalState;
}
/**
 * What a cache key is computed from (Decision 11).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KeyInput".
 */
export interface KeyInput {
  /**
   * The vendor class of the backend that decoded the source.
   */
  decoderClass: VendorClass;
  /**
   * The source's fingerprint (the asset's `fingerprint`).
   */
  fingerprint: string;
  /**
   * The recipe's parameters (a tier, a codec, thumbnail times, …).
   */
  params: unknown;
  recipe: string;
  recipeVersion: number;
  renderVersion: number;
}
/**
 * One directory the catalog knows (Decision 27) as the walker holds it. A line of a scan
 * job's `in/dirs.ndjson` is `{dir, mtimeNs, listed}` (written by the indexer; `listed`
 * becomes `listed_gen` of the scan's generation) with these fields optional
 * ([`crate::walk::KnownDirs::from_ndjson`]):
 *
 * - `mtime_ns`: the mtime its last listing recorded (`DirDone.mtime_ns`); a poll re-lists the
 *   directory when it differs;
 * - `entries`: how many entries that listing held: a listing that drops from N > 0 to 0 is
 *   `DIR_EMPTY_SUSPECT` (Decision 25), the root's is `ROOT_EMPTY_SUSPECT` (Decision 18);
 * - `listed_gen`: the full-scan generation in which it was last listed completely; a
 *   resumed full scan of that generation skips its listing and still descends;
 * - `mount_root`: it was the root of a nested mount; when it no longer is, its subtree is
 *   `ROOT_UNMOUNTED` (Decision 17), never listed and never missing;
 * - `volume`: that nested mount's volume as last listed (`DirDone.volume`); a different
 *   volume there now (a different key its file ids and sample do not confirm,
 *   [`crate::volume::same_volume`]) is `ROOT_VOLUME_CHANGED`, also never listed and never
 *   missing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "KnownDir".
 */
export interface KnownDir {
  dir: RawRel;
  entries?: number;
  listedGen?: number;
  mountRoot?: boolean;
  mtimeNs?: string;
  volume?: VolumeIdentity;
}
/**
 * One layer verdict: a skip code an export would meet, for an item or an asset.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LayerFact".
 */
export interface LayerFact {
  asset?: string;
  code: string;
  /**
   * The code's own details (`reason`, `matte`, `line`, …).
   */
  details?: {
    [k: string]: unknown;
  };
  item?: string;
}
/**
 * The `library.batch` call's params.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryBatchCall".
 */
export interface LibraryBatchCall {
  /**
   * A plain file name inside the job's `out/`.
   */
  file: string;
  seq: number;
}
/**
 * One line of `in/files.ndjson`: a catalogued file to read (Decision 20).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryFileLine".
 */
export interface LibraryFileLine {
  expect: Expect;
  id: number;
  rel: RawRel;
}
/**
 * `library.hash` (Decision 38): as [`LibraryProbeParams`], without the extension filter.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryHashParams".
 */
export interface LibraryHashParams {
  files?: string;
  hydrate: boolean;
  items: string[];
  library: string;
  readBps?: number;
  root: string;
  volume: VolumeIdentity;
}
/**
 * What `library.hash` reports: one value per item (`blake3:<hex>`) went through `item`;
 * here only the counts.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryHashResult".
 */
export interface LibraryHashResult {
  changed: number;
  datalessPolicy: string;
  states: {
    [k: string]: number;
  };
}
/**
 * `library.probe` (Decision 34): items are catalog file ids (decimal strings); the
 * `in/files.ndjson` grant holds a [`FileLine`] for each, and only the lines named by `items`
 * run (the engine's `restrict` narrows `items`, not the file).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryProbeParams".
 */
export interface LibraryProbeParams {
  /**
   * Extensions to probe (lower case, no dot); absent probes everything (`kinds: all`).
   * Others are `skipped` with code [`KIND_FILTER`] (Decision 37).
   */
  extensions?: string[];
  /**
   * The grant that holds the lines.
   */
  files?: string;
  /**
   * The library's setting: a placeholder is read only when `true` (Decision 6).
   */
  hydrate: boolean;
  items: string[];
  library: string;
  /**
   * The library's bandwidth budget for this job's slot, in bytes per second (Decision 36).
   */
  readBps?: number;
  root: string;
  /**
   * The stored identity the root is judged against before and during the job.
   */
  volume: VolumeIdentity;
}
/**
 * What `library.probe` reports: outcomes by state (the outcomes themselves went through
 * `library.probed`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryProbeResult".
 */
export interface LibraryProbeResult {
  /**
   * Files whose outcome was `changed`: their directories need a rescan (Task 5).
   */
  changed: number;
  datalessPolicy: string;
  states: {
    [k: string]: number;
  };
}
/**
 * The `library.probed` call's params.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryProbedCall".
 */
export interface LibraryProbedCall {
  results: ProbeOutcome[];
}
/**
 * What `library.probed` reports for one file.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProbeOutcome".
 */
export interface ProbeOutcome {
  /**
   * The error code of a state other than `present`.
   */
  code?: string | null;
  file: number;
  /**
   * `fp2`, whenever the file could be read that far, even if the probe failed.
   */
  fingerprint?: string | null;
  probe?: Probe | null;
  probeVersion: number;
  state: string;
}
/**
 * What the server needs to register an asset: its kind and that kind's fields (the
 * `asset.add` fields, plan 4C Task 7). Its serde form is what `asset.probe` answers
 * (`@finisher/core-types` exports it as `Probe`); absent fields are omitted, never `null`
 * (the contract schema types each one optional, not nullable: `fin_core::json_schema_with`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Probe".
 */
export interface Probe {
  audio?: AudioInfo;
  /**
   * `blake3:` + 64 hex of the whole file, read through the probe's own handle: filled by
   * `asset.probe`'s entries ([`probe_svg`], [`probe_with_svg`] with a `hash_max`) for a file
   * of at most [`CONTENT_HASH_MAX_BYTES`] (arch D40, plan arch-schema9 Task 9; a larger file
   * is hashed later, Task 11). `asset.add` carries it as the asset's `contentHash`.
   */
  contentHash?: string;
  /**
   * Seconds: `media` and `lottieTemplate` only.
   */
  duration?: Rational;
  fingerprint: string;
  /**
   * A font's whole-file SHA-256, format and faces (Decision 37).
   */
  font?: FontFile;
  /**
   * `image` and `svg`: the pixel size.
   */
  image?: ImageInfo;
  kind: AssetKind;
  lottie?: LottieInfo;
  lut?: LutInfo;
  /**
   * MP4/MOV, WebM/Matroska: what the file is (sub-project 6 spec §6.3): display size and
   * rotation, colour, HDR, VFR, edit lists. In the `asset.probe` answer only: an
   * `asset.add` never carries it (spec §4.4).
   */
  media?: MediaInfo;
  size: number;
  /**
   * `svg`: the font families its text uses, as usvg resolves them. Never filled here: the
   * probe only runs the sanitiser's pre-pass, and `finisherd` fills it from `media.svgCheck`'s
   * answer (the conversion runs only in that throwaway worker, 6D Decision 13). In the
   * `asset.probe` answer only, never stored: `asset.probe` with a project refuses an SVG
   * whose families the project does not all pin (`FONT_UNPINNED`).
   */
  svgFonts?: string[];
  video?: VideoInfo;
}
/**
 * `library.scan`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryScanParams".
 */
export interface LibraryScanParams {
  /**
   * `mode: dirs`: the directories to list.
   */
  dirs?: RawRel[];
  excludes: ExcludeSpec;
  /**
   * The generation a full scan writes (`gen`; a word reserved in Rust 2024).
   */
  gen: number;
  library: string;
  mode: LibraryScanMode;
  /**
   * The library's canonical root: an absolute directory.
   */
  root: string;
  /**
   * Read threads; absent means 64 (local roots), the service passes 32 for network and
   * sync roots (Decision 9).
   */
  threads?: number;
  /**
   * Scaled deadlines. Test builds only: a release worker refuses the field.
   */
  timing?: Timing;
  /**
   * The library's stored volume identity, which the first stat is judged against
   * (Decision 17); absent for the first scan of a new library.
   */
  volume?: VolumeIdentity;
}
/**
 * How long the walker waits.
 *
 * - `first_stat`: the root's first stat of a walk, spin-up included (60 s); past it the
 *   root is `timeout` and the walk answers offline;
 * - `entry`: one step of a directory read (its open, a batch of names, one entry's stat;
 *   30 s); a read with no step for that long leaves the directory `unreadable` with code
 *   `TIMEOUT` and the walk goes on (its thread is left behind);
 * - `flush`: a batch holding anything is handed to the sink at least this often (5 s), so a
 *   slow walk still reports progress per directory.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Timing".
 */
export interface Timing {
  entry: number;
  firstStat: number;
  flush?: number;
}
/**
 * What a scan did (`WalkSummary`, with the identity it measured).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LibraryScanResult".
 */
export interface LibraryScanResult {
  batches: number;
  /**
   * The process's dataless policy, as the OS reports it (`off` on macOS, Decision 6).
   */
  datalessPolicy: string;
  entries: number;
  /**
   * The identity the first stat measured (refreshed into the library after a full scan).
   */
  identity: VolumeIdentity;
  incomplete: number;
  listed: number;
  skipped: number;
  /**
   * Read threads still stuck in an abandoned read when the walk ended.
   */
  stuck: number;
  timeouts: number;
  unchanged: number;
}
/**
 * Samples above full scale.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenClipped".
 */
export interface ListenClipped {
  /**
   * The first frame holding one, on the timeline (exact: its sample index ÷ 48,000).
   */
  firstAt?: Rational;
  /**
   * Samples (each channel's) whose magnitude is above 1.0.
   */
  samples: number;
}
/**
 * Where the sources were read from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenJobStats".
 */
export interface ListenJobStats {
  /**
   * The `media` object of the job's `job.done` (6C Task 22): present when diagnostics were on
   * at the worker; `finisherd` reads it when the job ends and it holds no path or name.
   */
  media?: JobMedia;
  /**
   * Assets decoded from their original (no entry, or one that did not verify).
   */
  sourcesDecoded: number;
  /**
   * Assets read from their `pcm48` cache entry (the manifest's `pcm`).
   */
  sourcesFromCache: number;
}
/**
 * One of the loudest moments: the 3 s window starting at `at` (clipped to the range start)
 * read `shortTerm` LUFS.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenMoment".
 */
export interface ListenMoment {
  at: Rational;
  shortTerm: number;
}
/**
 * `media.listen` v1: measure `[from, to)` of `timeline`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenParams".
 */
export interface ListenParams {
  /**
   * The branch of the snapshot (an id, a name or `<name>#<id>`).
   */
  branch?: string;
  from: Rational;
  /**
   * One sample per window of [`listen_windows`]; a plan the worker evaluates differently is
   * `PLAN_MISMATCH`. A submitter leaves them out: the kind's `prepare` computes them from the
   * snapshot it writes and hands them to the worker as `start.job.extra.planSamples` (and in
   * `in/params.json` for `--replay`).
   */
  planSamples?: PlanSample[];
  /**
   * The project measured. Only the host reads it (the kind's `dedupe` and `prepare`).
   */
  projectId?: string;
  /**
   * The branch's rev the submitter saw: part of the job's identity (`dedupe`).
   */
  rev?: number;
  timeline: string;
  to: Rational;
}
/**
 * What `media.listen` v1 answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenResult".
 */
export interface ListenResult {
  from: Rational;
  mix: ListenStats;
  notes: ListenNote[];
  /**
   * The branch rev of the snapshot measured.
   */
  rev: number;
  stats: ListenJobStats;
  timeline: string;
  to: Rational;
  /**
   * The tracks with items in the range, in the timeline's order.
   */
  tracks: ListenTrack[];
}
/**
 * What one mix (the master bus, or one track's items alone) measured (Decision 21).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenStats".
 */
export interface ListenStats {
  clipped: ListenClipped;
  /**
   * Integrated loudness, LUFS; absent when nothing is above the −70 LUFS gate.
   */
  integrated?: number;
  /**
   * Up to 5 short-term (3 s) loudness maxima, loudest first, at least 3 s apart.
   */
  loudest: ListenMoment[];
  /**
   * Loudness range, LU.
   */
  range: number;
  /**
   * dBFS; absent for silence.
   */
  samplePeak?: number;
  /**
   * Runs of 10 ms blocks whose louder channel's RMS is below −60 dBFS, lasting 0.5 s or more
   * (or of any length when they touch an edge of the range, clipped there), at 10 ms resolution
   * from the range start.
   */
  silences: ListenSpan[];
  /**
   * dBTP; absent for silence.
   */
  truePeak?: number;
}
/**
 * A span of the timeline, `[from, to)`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenSpan".
 */
export interface ListenSpan {
  from: Rational;
  to: Rational;
}
/**
 * One track's own statistics.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ListenTrack".
 */
export interface ListenTrack {
  stats: ListenStats;
  /**
   * The track of the measured timeline (a nested timeline's items count for the track their
   * compound clip is on).
   */
  track: string;
}
/**
 * A plugin in search results: its newest version that is not yanked.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Listing".
 */
export interface Listing {
  id: string;
  /**
   * Why this host would refuse `latest` (`PLUGIN_HOST_API`'s details); absent when it
   * would not. Nothing is hidden for it (#428).
   */
  incompatible?: Incompatible;
  kind: PluginKind | string;
  latest: string;
  license: string;
  /**
   * Why this host cannot use `latest` at all (#652): install refuses it
   * `PLUGIN_HOST_TOO_OLD` with these keys. Nothing is hidden for it.
   */
  needsNewerHost?: NeedsNewerHost;
  /**
   * Why this host's Node would refuse `latest` (`PLUGIN_NODE_VERSION`'s details, #535); absent
   * when it would not, or when this host's Node is unknown.
   */
  nodeExcluded?: NodeExcluded;
  /**
   * Why this host's platform would refuse `latest` (`PLUGIN_PLATFORM`'s details, #481);
   * absent when it would not. A listing may carry both marks.
   */
  platformExcluded?: PlatformExcluded;
  registryId: string;
  /**
   * Versions offered to new installs (not yanked), oldest first.
   */
  versions: string[];
}
/**
 * Why this host cannot use a version: the signed `custom` keys it does not understand
 * (`PLUGIN_HOST_TOO_OLD`'s `keys`, #652), sorted; `kind` for a kind it does not know,
 * `platforms` for a platform it does not know.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NeedsNewerHost".
 */
export interface NeedsNewerHost {
  keys: string[];
}
/**
 * Why this host's Node would refuse a node plugin: exactly `PLUGIN_NODE_VERSION`'s details.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NodeExcluded".
 */
export interface NodeExcluded {
  /**
   * The Node this host runs plugins on.
   */
  node: string;
  /**
   * The plugin's Node range (`runtime.node`), as `VersionReq` prints it: the Node it wants.
   */
  wanted: string;
}
/**
 * Why this host's platform would refuse a package: exactly `PLUGIN_PLATFORM`'s plan-time details.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PlatformExcluded".
 */
export interface PlatformExcluded {
  /**
   * This host's platform.
   */
  platform: Platform;
  /**
   * The package's platforms, sorted by spelling, once each; a registry's may hold one this
   * host does not know (#652).
   */
  platforms: (Platform | string)[];
}
/**
 * One locked token role that plugins cannot override and panels never receive.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LockedToken".
 */
export interface LockedToken {
  category: LockedCategory;
  name: string;
}
/**
 * `log`: rate-limited, scrubbed and capped by the host, written to the server log, never
 * journaled.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Log".
 */
export interface Log {
  level: LogLevel;
  msg: string;
}
/**
 * One rendered frame of a `media.look`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookFrame".
 */
export interface LookFrame {
  at: Rational;
  /**
   * Relative to `out/` in a worker's result; the frame's final absolute path in the job's
   * stored result, once the kind's `onSucceeded` has moved it.
   */
  file: string;
  height: number;
  /**
   * One per asset whose proxy stood in for an original that is gone
   * ([`LookNoticeReason::OriginalOffline`]); absent when none.
   */
  notices?: LookNotice[];
  /**
   * The plan's BLAKE3 (lowercase hex).
   */
  plan: string;
  /**
   * The assets whose proxy was listed in the manifest but could not be read (their layers
   * read the original); absent when none.
   */
  proxyFallbacks?: LookProxyFallback[];
  /**
   * Where the frame's pictures came from.
   */
  source: LookSource;
  width: number;
}
/**
 * Something a frame's reader wants said that is not a fallback or a skipped layer: one per
 * asset and reason.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookNotice".
 */
export interface LookNotice {
  asset: string;
  /**
   * For people: [`ORIGINAL_OFFLINE`] for `originalOffline`.
   */
  message: string;
  reason: LookNoticeReason;
}
/**
 * Why a layer that had a proxy read its original instead (`LookFrame.proxyFallbacks`): the
 * entry or its files were gone, changed or unreadable between the manifest and the open.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookProxyFallback".
 */
export interface LookProxyFallback {
  asset: string;
  /**
   * `missing`, `changed`, `invalid` (the entry's files do not agree with each other or the
   * original) or `decode` (a proxy frame did not decode).
   */
  reason: string;
}
/**
 * `media.look` v1: frames of `timeline` at each time in `at`, as PNGs in `out/`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookParams".
 */
export interface LookParams {
  /**
   * Timeline times in seconds, 1 to [`LOOK_MAX_TIMES`] of them.
   */
  at: Rational[];
  /**
   * The branch of the snapshot (an id, a name or `<name>#<id>`).
   */
  branch?: string;
  /**
   * Read the originals only: a layer never reads a proxy (`fin look --originals`, plan
   * 6B-1 Task 16). Part of the job's identity (`dedupe`).
   */
  originals?: boolean;
  /**
   * Where the kind's `onSucceeded` moves the frames: absolute, or relative to the project
   * folder; `workspace/shared/look/` when absent. Never inside `.finisher/` or `assets/`
   * (`EXPORT_DESTINATION`). The worker ignores it.
   */
  outDir?: string;
  /**
   * The stem of the files written: `out/<outName>-<i>.png`. `[A-Za-z0-9_-]`, 1 to
   * [`OUT_NAME_MAX`] characters.
   */
  outName: string;
  /**
   * One sample per time in `at` (spec §3.3: every time for `media.look`); a plan the worker
   * evaluates differently is `PLAN_MISMATCH`. A submitter leaves them out: the kind's
   * `prepare` computes them from the snapshot it writes and hands them to the worker as
   * `start.job.extra.planSamples` (and in `in/params.json`, with the rest of these params,
   * for `--replay`).
   */
  planSamples?: PlanSample[];
  /**
   * The project the look is of. Only the host reads it (the kind's `dedupe` and `prepare`);
   * the worker works from the job directory.
   */
  projectId?: string;
  /**
   * The branch's rev the submitter saw: part of the job's identity (`dedupe`). `prepare`
   * snapshots the head it finds, and `in/snapshot.json` says which rev that was.
   */
  rev?: number;
  /**
   * The frame size; the timeline's resolution when absent. Each side 1 to
   * [`LOOK_MAX_SIDE`].
   */
  size?: Size;
  timeline: string;
}
/**
 * What `media.look` v1 answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookResult".
 */
export interface LookResult {
  adapter: GpuAdapter;
  /**
   * In `at` order.
   */
  frames: LookFrame[];
  /**
   * The branch rev of the snapshot drawn: the host's, from the snapshot its `prepare` wrote
   * when the job ran (`extra.rev`), which may be past the params' `rev` (#688). The worker
   * leaves it out; the host sets it on the result it keeps.
   */
  rev?: number;
  /**
   * Every frame's, in `at` order, bottom layer first within a frame.
   */
  skipped: LookSkipped[];
  stats: LookStats;
}
/**
 * A layer, or an effect or mask of a drawn one, that a frame left out (spec §2.7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookSkipped".
 */
export interface LookSkipped {
  at: Rational;
  /**
   * `CODEC_UNAVAILABLE`, `ORIGINALS_MISSING`, `LAYER_UNAVAILABLE`, `MEDIA_CORRUPT`, …
   */
  code: string;
  details: unknown;
  /**
   * Whether the layer itself is in the frame: `true` for every part a drawn layer is drawn
   * without (an effect or mask not drawn yet, `LUT_INVALID`, `MATTE_MISSING`,
   * `COLOUR_PROFILE_UNSUPPORTED`, …); absent (`false`) when the layer is missing from the
   * frame.
   */
  drawn?: boolean;
  item: string;
  kind: ItemKind;
}
/**
 * What a warm worker reused (spec §3.2 item 1: caches keyed by content).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LookStats".
 */
export interface LookStats {
  /**
   * The GPU device and pipelines were made by an earlier job of this worker.
   */
  deviceReused: boolean;
  media?: JobMedia;
  /**
   * Sources opened (container parsed, decoder made) by this job.
   */
  sourcesOpened: number;
  /**
   * Sources an earlier job of this worker had open.
   */
  sourcesReused: number;
  /**
   * Jobs this worker ran, this one included.
   */
  workerJobs: number;
}
/**
 * One `lowContrast` warning for a theme whose resolved tokens fail WCAG AA on at least one pair.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LowContrastWarning".
 */
export interface LowContrastWarning {
  /**
   * Always `"lowContrast"`.
   */
  code: string;
  /**
   * Detailed failing pairs with measured and required contrast ratios.
   */
  pairs: ContrastIssue[];
  /**
   * Unique failing foreground role names in [`CONTRAST_PAIRS`] order.
   */
  roles: string[];
  theme: string;
}
/**
 * A `luts` entry.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "LutContribution".
 */
export interface LutContribution {
  /**
   * The package path of the `.cube` file.
   */
  file: string;
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
   */
  name: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Manifest".
 */
export interface Manifest {
  contributes?: Contributes;
  /**
   * The host API range this plugin works with (`^1.0`).
   */
  hostApi: string;
  id: PluginId;
  kind: PluginKind;
  /**
   * An SPDX expression.
   */
  license: string;
  locales?: string[];
  /**
   * Always 1.
   */
  manifestVersion: number;
  /**
   * The package directory holding `<locale>.json` ICU catalogues.
   */
  messages?: string;
  models?: ModelRef[];
  permissions?: Permission[];
  /**
   * Code plugins only.
   */
  platforms?: Platform[];
  /**
   * The `preview` contribution kinds it contributes (fc §3.14's stability marks; every
   * `ui.*` kind), each once: exactly those, else `PLUGIN_MANIFEST_INVALID {path: /preview,
   * reason: previewUndeclared | previewUnused, kinds}`. The install plan warns `previewApi
   * {kinds}`, since the host may change such a kind in a minor. Host feature
   * `field:preview`; an explicit `null` is refused, as for `requires`.
   */
  preview?: ContributionKind[];
  publisher: Publisher;
  /**
   * The host-API feature ids this plugin requires (arch D39, #300): every contribution kind it
   * contributes and every later field it sets (`kind:captionStyles`,
   * `field:hooks[].onTimeout`), plus any host method, model or wire feature it relies on
   * (`call:media.pcm`). Absent: a legacy 1.x manifest, checked by `hostApi` alone; present,
   * even empty: checked by ids, and refused by a host that lacks one (`PLUGIN_HOST_API
   * {missing}`). Hosts built before this key refuse it as an unknown field.
   * An explicit `null` is refused (a schema error), never read as absent: that would pick
   * legacy validation silently.
   */
  requires?: FeatureId[];
  /**
   * Code plugins only.
   */
  runtime?: Runtime;
  /**
   * Semver 2.0 without build metadata, immutable once published.
   */
  version: string;
}
/**
 * A model a code plugin needs (spec §8.2); never inside the package. One file (`url`) or a
 * file set (`files`), exactly one of them (plan 8C Decision 10): for a set, `sha256` is
 * `validate::models::set_digest` of its files and `bytes` their total, so a recipe's model
 * hashes cover every file.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelRef".
 */
export interface ModelRef {
  attribution?: string;
  bytes: number;
  /**
   * A file set: an ONNX graph beside its external data, vocabularies.
   */
  files?: ModelFile[];
  id: string;
  /**
   * The content languages it serves (plan 8C Task 29): BCP 47 tags in fin-core's canonical
   * form, each once, at least one, within each naming analyzer's `appliesTo.languages` when
   * that list is non-empty. Absent: every language its analyzers cover. An analysis in a
   * language runs on the models that serve it (`field:models[].languages`).
   */
  languages?: string[];
  license: string;
  provenance?: string;
  /**
   * A message key in the `en` catalogue.
   */
  purpose: string;
  sha256: string;
  /**
   * One file's HTTPS URL.
   */
  url?: string;
}
/**
 * One file of a model's file set, stored at `name` in the model's directory.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelFile".
 */
export interface ModelFile {
  bytes: number;
  /**
   * A plain name, `[A-Za-z0-9][A-Za-z0-9._-]{0,127}`, unique in the set: the name the
   * graph references.
   */
  name: string;
  sha256: string;
  url: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Publisher".
 */
export interface Publisher {
  name: string;
  url?: string;
}
/**
 * One asset of the manifest.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ManifestAsset".
 */
export interface ManifestAsset {
  asset: string;
  fingerprint: string;
  /**
   * The original (`asset:<id>`). The binding says where it is, or why it is absent (6A's
   * refusals: `escapes`, `link`, `changed`, … which the worker's `ORIGINALS_MISSING {reason}`
   * says; none: `notFound`).
   */
  input: InputName;
  kind: AssetKind;
  /**
   * The proxies the media cache holds for this asset's fingerprint when the manifest was
   * written (spec §4.2 "from 6B"; plan 6B-1 Task 16), pinned for the job's life by the host.
   * A layer reads the `1080` one only under [`LayerReads::ProxyFirst`] (a `media.look` that
   * does not ask for originals; [`ManifestAsset::proxy_for`]).
   */
  proxies?: ManifestProxy[];
}
/**
 * One proxy entry of the media cache (`cache/media/<key[0..2]>/<key>/`): `proxy.mp4`,
 * `table.bin` (the original's sample table) and `meta.json` (plan 6B-1 Decision 7).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ManifestProxy".
 */
export interface ManifestProxy {
  codec: ProxyCodec;
  /**
   * The entry's directory (`cache:<key>`).
   */
  input: InputName;
  /**
   * The entry's cache key.
   */
  key: string;
  tier: ProxyTier;
}
/**
 * Font bytes for captions (plan 6A Decision 3): the server's font cache, read-only, then the
 * project's font asset files by SHA-256.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ManifestFonts".
 */
export interface ManifestFonts {
  /**
   * `<server-data>/fonts` (`fonts`).
   */
  cacheInput?: InputName;
  files?: FontFileRef[];
}
/**
 * One `pcm48` entry of the media cache (`cache/media/<key[0..2]>/<key>/`): `meta.json` and its
 * chunks (plan 6C Decision 7). The worker reads it through `audio_src::CachedSource`, which
 * recomputes the key from `meta.json` and checks every chunk's size and BLAKE3.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ManifestPcm".
 */
export interface ManifestPcm {
  /**
   * The entry's directory (`cache:<key>`).
   */
  input: InputName;
  /**
   * The entry's cache key.
   */
  key: string;
}
/**
 * One mark: the index of its word, segment or silence in the transcript, its span, and for
 * words and fillers the word's display text.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Mark".
 */
export interface Mark {
  endMs: number;
  index: number;
  startMs: number;
  text?: string;
}
/**
 * The marks of one set in `[fromMs, toMs)`: `total` marks are in the window; every `step`-th
 * is kept (with the first and the last), at most the caller's `max`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Marks".
 */
export interface Marks {
  fromMs: number;
  marks: Mark[];
  set: MarkSet;
  /**
   * `k = ⌈total / max⌉` (1 when nothing is dropped, 0 when `max` is 0).
   */
  step: number;
  toMs: number;
  total: number;
}
/**
 * `media.matteEncode` v1: encode the chunks in `in/` against `in/table.bin`. `source` is the
 * asset whose frames the alpha follows; the host's fields (`branch`, `txId`, `producer`, `author`) say
 * where the result is committed and whose chunks `prepare` copies; the worker reads only
 * `frames`, `width` and `height`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MatteEncodeParams".
 */
export interface MatteEncodeParams {
  /**
   * The author of the commit (the caller's, as a `tx.commit`'s).
   */
  author?: string;
  branch?: string;
  frames: number;
  height: number;
  /**
   * The finished producer job whose chunks the host staged (`prepare` copies them into `in/`).
   */
  producer?: string;
  projectId: string;
  /**
   * The source asset (kind `media`, with video).
   */
  source: string;
  /**
   * The transaction the host commits the matte's `asset.add` under.
   */
  txId?: string;
  width: number;
}
/**
 * What a `media.matteEncode` answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MatteEncodeResult".
 */
export interface MatteEncodeResult {
  /**
   * The encoder that made it (`svt-av1`).
   */
  backend: string;
  codec: VideoCodec;
  frames: number;
  height: number;
  width: number;
}
/**
 * What `media.capabilities` v2 answers: per codec, profile and bit depth what this machine
 * decodes and encodes and through which backend (with guidance for every gap), the audio
 * codecs, the encoders that passed their test clip (and those left out), the decoders the
 * probe dropped, whether a timeout made the answer provisional, the GPU a render would use and
 * the worker.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaCapabilities".
 */
export interface MediaCapabilities {
  audio: AudioCodecCaps[];
  codecs: CodecCaps[];
  /**
   * Platform decoders whose fixture failed or timed out (absent when none did).
   */
  dropped?: DroppedDecoder[];
  encoders: EncoderCaps[];
  /**
   * Hardware encoders that failed their test clip (absent when none did).
   */
  excluded?: ExcludedEncoder[];
  gpu?: GpuAdapter | null;
  /**
   * A timeout left something out (an encoder's clip or intra-only clip hung, a decoder's
   * fixture passed its deadline): perhaps the machine's load, so `finisherd` asks again
   * later. Absent when the answer is final.
   */
  provisional?: boolean;
  worker: WorkerInfo;
}
/**
 * The worker binary's versions and confinement (v2).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkerInfo".
 */
export interface WorkerInfo {
  /**
   * The worker's [`QUALITY_CHECK_VERSION`](super::QUALITY_CHECK_VERSION) (6E Task 30): a kept
   * result of another version is stale. An answer from before it has none.
   */
  qualityCheck?: number;
  /**
   * [`RENDER_VERSION`](crate::RENDER_VERSION): part of every cache key (spec §2.5).
   */
  renderVersion: number;
  sandbox: WorkerSandbox;
  /**
   * The compositor's pipeline set (`fin_compositor::shader_digest`: its WGSL and pipeline
   * code, 16 hex digits): part of the GPU shader cache's key (sp6 §26.7 answer 8). An answer
   * from before it has none.
   */
  shaderDigest?: string;
  /**
   * The `fin-workers` crate's version.
   */
  version: string;
}
/**
 * `media.pcm` (`media:read`): copies a range of the input's decoded audio (`f32`
 * little-endian) into this job's `in/` as one file. Exactly one of `fingerprint` and `asset`;
 * the whole input when `range` is absent (within [`MAX_PCM_RANGE_MS`]). Only the rate and
 * layout of an existing feed recipe are served (16 kHz mono in 8C).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaPcm".
 */
export interface MediaPcm {
  asset?: string;
  channels: number;
  fingerprint?: string;
  range?: MsRange;
  rate: number;
}
/**
 * A range of source time, `fromMs < toMs`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MsRange".
 */
export interface MsRange {
  fromMs: number;
  toMs: number;
}
/**
 * `media.pcm`'s reply: the file's name in `in/` and the samples it holds.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaPcmReply".
 */
export interface MediaPcmReply {
  channels: number;
  /**
   * A plain name in this job's `in/` (`pcm-<n>.f32`).
   */
  file: string;
  /**
   * Sample frames in the file.
   */
  frames: number;
  rate: number;
  /**
   * The first frame's index in the whole input.
   */
  startSample: number;
}
/**
 * `media.probe` v1: probe the file whose in-process fingerprint is `fingerprint`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaProbeParams".
 */
export interface MediaProbeParams {
  /**
   * A catalogued library file; absent, the job's [`media_probe_input`].
   */
  file?: ProxyLibraryFile;
  /**
   * The in-process probe's fingerprint of the file: the worker's must equal it, else the
   * job fails `FILE_CHANGED` (the file changed between the two probes).
   */
  fingerprint: string;
  /**
   * Hash the whole file when it is at most `fin_probe::CONTENT_HASH_MAX_BYTES` (what
   * `asset.probe` answers as `contentHash`).
   */
  hash?: boolean;
  /**
   * An opaque digest of which file the job binds (the host's hash of its canonical path, or
   * of its library and chain), never the path itself: with `fingerprint` the job's identity,
   * so concurrent probes of one file share a job and two files that only share a fingerprint
   * do not.
   */
  source: string;
}
/**
 * A library file the `proxy540` and `pcm16m` stages hand the worker (5D Decision 39): the
 * library's root by name (`library:<library>`, #327: the binding holds the root here and the
 * facts the opener checks), and the file's raw chain below it in `fin-library`'s wire form
 * (`RawRel`), which the worker decodes. `root`, `expect` and `hydrate` are what the host binds
 * from its registry and catalogue: host only, the worker reads the binding's and its params
 * carry none of them (`workerParams`, #327, #654).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyLibraryFile".
 */
export interface ProxyLibraryFile {
  /**
   * `fin-library`'s `Expect`: `{size, mtimeNs, fileId?, dev?}`. Host only: the submitted
   * params must carry it (`validateJobParams`), the materialiser binds it, and the worker's
   * params leave it out (#654).
   */
  expect?: unknown;
  /**
   * The library hydrates cloud-only files when read. Host only, as `expect`.
   */
  hydrate?: boolean;
  /**
   * `library:<library>`.
   */
  input: InputName;
  library: string;
  /**
   * `fin-library`'s `RawRel`: `{components: [<base64>]}`.
   */
  rel: unknown;
  /**
   * The library's canonical root (absolute). Host only: the materialiser binds it, and the
   * worker's params never carry it (`workerParams`, #327).
   */
  root?: string;
}
/**
 * One served extension.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MediaTypeRow".
 */
export interface MediaTypeRow {
  contentType: string;
  ext: string;
}
/**
 * The answer of [`Store::merge`](crate::Store::merge): merge group `merge_id`'s records on
 * the target, in order (or planned and rolled back, `dry_run`); `merged`: the source txIds
 * they copy; `skipped`: the candidates that conflict and were left on the source (with
 * `skipConflicting`; they are offered again by the next merge); `excluded`: source records
 * never offered (`DROPPED`, `UNDOES_TARGET_RECORDS`); `not_included`: the origin roots of the
 * candidates the merge's `include` and `sourceUpTo` left on the source, oldest first (plan 5E
 * Decision 6; omitted when empty); `present`: the source txIds left out as already present
 * because the target's assets hold the values their `asset.hash` and `asset.update` ops set
 * (arch D40, #639; omitted when empty); `source_state`: the source branch's state after
 * the merge; `origins`: `merged` with the records their `origin` chains lead to (a copy of a
 * copy), first seen first (7A Decision 27). A retry of a committed merge answers from the
 * log: its records and their origins, `skipped`, `excluded`, `not_included` and `present` empty,
 * `dry_run` false.
 * Nothing left to merge is an empty answer, not an error.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MergeReport".
 */
export interface MergeReport {
  committed: CommittedTx[];
  dryRun: boolean;
  excluded: Conflict[];
  mergeId: string;
  merged: string[];
  notIncluded?: string[];
  origins?: string[];
  /**
   * As [`HistoryResult::placements`], each with its copy's txId, plus the `conflict`
   * placements of skipped candidates (a retry answers with the copies' stored ones only, as
   * its `skipped` is empty).
   */
  placements?: Placement[];
  present?: string[];
  skipped: Conflict[];
  sourceState: BranchState;
}
/**
 * A `models.watch` event for a choice made or taken back (`models.choose`, plan 8C Task 29),
 * from any client: the model, the plugin it was chosen for, and whether it is chosen now.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelChoiceEvent".
 */
export interface ModelChoiceEvent {
  chosen: boolean;
  id: string;
  plugin: string;
  sha256: string;
}
/**
 * One `models.watch` event (and fin-node's `ModelStore` status): a model's state and progress.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelEvent".
 */
export interface ModelEvent {
  bytes: number;
  error?: CoreError;
  id: string;
  /**
   * Bytes downloaded so far (`bytes` once downloaded).
   */
  received: number;
  sha256: string;
  state: ModelState;
  /**
   * `ready`, from fin-node only: the files' recorded identities as JSON text, kept unparsed
   * (its integers can exceed 2^53). Never sent to clients.
   */
  verified?: string;
}
/**
 * One `models.list` row: a model an enabled plugin's manifest names, with what people are
 * shown before and after it downloads (size, licence, attribution).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ModelInfo".
 */
export interface ModelInfo {
  attribution?: string;
  bytes: number;
  /**
   * A person chose it on this server for one of its plugins (`models.choose`, Task 29): only
   * chosen models are fetched and analyses run on them alone.
   */
  chosen?: boolean;
  /**
   * The plugins it is chosen for (a choice is per plugin and model), sorted.
   */
  chosenBy?: string[];
  error?: CoreError;
  id: string;
  /**
   * The content languages it serves, as its manifest lists them (plan 8C Task 29); absent:
   * every language its analyzers cover.
   */
  languages?: string[];
  /**
   * When a job last used it (Unix ms).
   */
  lastUsedAt?: number;
  /**
   * The model's SPDX licence id.
   */
  licence: string;
  /**
   * The bytes a download stopped by an unchoice kept for resume (8C Task 29); absent when
   * none. `models.rm` deletes them.
   */
  partialBytes?: number;
  /**
   * The enabled plugins whose manifests name it.
   */
  plugins: string[];
  provenance?: string;
  received: number;
  sha256: string;
  /**
   * Absent: never fetched on this server.
   */
  state?: ModelState;
}
/**
 * A span of source time, `[startMs, endMs]`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "MsSpan".
 */
export interface MsSpan {
  endMs: number;
  startMs: number;
}
/**
 * `net.fetch`: brokered HTTPS egress (Decision 10). `grant` names a secret grant; in 8B
 * every such request answers `SECRET_MISSING {name}` (injection is 8G's).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NetFetch".
 */
export interface NetFetch {
  grant?: string;
  request: HttpRequest;
}
/**
 * The response's head; the body (at most 64 MiB) stays with the host and is read by
 * `net.read` through `handle` until the job ends (Decision 11).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NetFetchReply".
 */
export interface NetFetchReply {
  handle: string;
  headers: Header[];
  /**
   * The body's length in bytes.
   */
  length: number;
  /**
   * A cross-origin redirect, returned unfollowed (its `location` is in `headers`).
   */
  redirectNotFollowed?: boolean;
  status: number;
}
/**
 * `net.read`: a page of a held response body.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NetRead".
 */
export interface NetRead {
  handle: string;
  /**
   * At most the context's `pageBytes` (768,000 from finisherd; never above `PAGE_BYTES`).
   */
  length: number;
  offset: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "NetReadPage".
 */
export interface NetReadPage {
  bytesB64: string;
  /**
   * Whether the page reaches the end of the body.
   */
  eof: boolean;
}
/**
 * One original of the range.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "OriginalFact".
 */
export interface OriginalFact {
  asset: string;
  /**
   * The file's fast fingerprint now (`ok` only).
   */
  fingerprint?: string;
  /**
   * Whether `fingerprint` is the model's (`ok` only): `false` is `ASSET_CHANGED`.
   */
  fingerprintMatches?: boolean;
  /**
   * Absent for an asset id the project does not have.
   */
  kind?: AssetKind;
  /**
   * The shallow probe's error code for a media original that opened but does not parse
   * (`ok` only; the source cannot be decoded).
   */
  probeError?: string;
  state: OriginalState;
}
/**
 * The panel tables as data (the schema export's `x-panel`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PanelTables".
 */
export interface PanelTables {
  filterCases: FilterCase[];
  frameHeaders: HeaderRow[];
  frameOrigin: string;
  framePanelOriginToken: string;
  frameScheme: string;
  hostAppOrigin: string;
  hostFilterCases: HostFilterCase[];
  hostOriginCases: HostOriginCase[];
  hostReservedPrefix: string;
  hostStylesheetPath: string;
  mediaTypes: MediaTypeRow[];
  panelHeaders: HeaderRow[];
  panelScheme: string;
  resolverExcludes: string[];
  resolverRules: string;
  resourceTypes: string[];
  version: number;
}
/**
 * One parameter: its path in its scope, type, whether keyframes may animate it, default, unit
 * and fix text (`{min}`, `{max}`, `{unit}` and `{path}` are filled in errors).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ParamSpec".
 */
export interface ParamSpec {
  animatable: boolean;
  default: DefaultValue;
  fix: string;
  path: string;
  scope: Scope;
  type: ParamType;
  unit?: string | null;
}
/**
 * The project's own fields: a `Project` without its assets, bins and styles (entities of their
 * own) and with its timelines as ids, the main one first.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PatchProject".
 */
export interface PatchProject {
  contentLanguage?: string;
  fonts?: Fonts;
  id: string;
  name: string;
  rate: Rational;
  schemaVersion: number;
  timelines: string[];
}
/**
 * One committed record as a patch (`patches.subscribe`'s element): `rev` and `txId` let a
 * client match its own commit; `branch` is the branch that holds the record (an ancestor's
 * below a fork, as `CommittedTx.tx.branch`); `kind` is the record's kind, omitted for an
 * `edit`. A `resync` record carries no values: its patch was too large to send, and the
 * client reads `snapshot.get` instead. Empty parts are omitted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PatchRecord".
 */
export interface PatchRecord {
  author: string;
  branch: string;
  kind?: RecordKind;
  project?: PatchProject;
  removes?: Removed[];
  resync?: boolean;
  rev: number;
  txId: string;
  upserts?: Upsert[];
}
/**
 * An entity the change took out.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Removed".
 */
export interface Removed {
  id: string;
  kind: PatchKind;
}
/**
 * A `Timeline` without its tracks (the upsert lists their ids): the same fields, the same JSON.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PatchTimeline".
 */
export interface PatchTimeline {
  id: string;
  markers?: Marker[];
  name: string;
  rate: Rational;
  resolution: Resolution;
}
/**
 * A `Track` without its items (the upsert lists their ids): the same fields, the same JSON.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PatchTrack".
 */
export interface PatchTrack {
  /**
   * Decibels.
   */
  gain?: number;
  id: string;
  kind: TrackKind;
  lock?: boolean;
  mute?: boolean;
  name: string;
  solo?: boolean;
  transitions?: Transition[];
}
/**
 * The backend that decoded the source, and its class.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PcmDecoder".
 */
export interface PcmDecoder {
  backend: string;
  class: VendorClass;
}
/**
 * `media.pcm` v1: the `recipe` feed of the source whose content is `fingerprint`, which the
 * cache knows as `key`. A batch kind of one item, the fingerprint.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PcmParams".
 */
export interface PcmParams {
  /**
   * A project asset, through the job's `in/manifest.json`.
   */
  asset?: string;
  /**
   * The branch whose head names the asset (`main` when absent). Host only.
   */
  branch?: string;
  /**
   * The vendor class the host expects the source's decoder to have (part of the key).
   */
  decoderClass: VendorClass;
  /**
   * A library file (the `pcm16m` stage).
   */
  file?: ProxyLibraryFile;
  fingerprint: string;
  /**
   * [`pcm_key`] of the fields above: the worker writes `out/<key>/`.
   */
  key: string;
  /**
   * The layout the host planned (part of the key).
   */
  layout: PcmLayout;
  /**
   * The project that asked (host only, as `ProxyParams`).
   */
  projectId?: string;
  recipe: PcmRecipe;
}
/**
 * `in/pcm.json`: the `pcm48` entry `pcmKey` names, as an input (`cache:<key>`) the binding
 * places. Written when the host found the entry when the job was asked for; an entry gone since
 * is bound absent (the worker decodes).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PcmRef".
 */
export interface PcmRef {
  input: InputName;
  key: string;
}
/**
 * What `media.pcm` v1 answers for its item (the fingerprint).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PcmResult".
 */
export interface PcmResult {
  /**
   * The entry's bytes (its chunks, `meta.json` not included).
   */
  bytes: number;
  chunks: number;
  decoder: PcmDecoder;
  /**
   * Frames at the feed's rate.
   */
  frames: number;
  key: string;
  layout: PcmLayout;
  recipe: PcmRecipe;
  sourceChannels: number;
  sourceRate: number;
}
/**
 * What `propose` answers: the tx's id and its speculative bindings (placeholder to bare id;
 * none for a retried one not drawn now).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingProposed".
 */
export interface PendingProposed {
  bindings: {
    [k: string]: string;
  };
  txId: string;
}
/**
 * One row of [`Pending::rows`], in queue order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingRow".
 */
export interface PendingRow {
  argsHash: string;
  /**
   * The committed rev when it was proposed.
   */
  proposedRev: number;
  state: PendingState;
  txId: string;
}
/**
 * What `sendForm` and `markSent` answer: `tx.commit`'s `tx`, `generation` and `seenGeneration`,
 * sent as they are (every retry the same bytes).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingSendForm".
 */
export interface PendingSendForm {
  generation?: Generation;
  seenGeneration?: Generation;
  tx: PendingWireTx;
}
/**
 * The tx as sent: its own fields in its own order, with the floor after them when set. With no
 * floor these are exactly the tx's bytes, so a server at this build's version gets the form a
 * client before #720 sent, byte for byte.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PendingWireTx".
 */
export interface PendingWireTx {
  /**
   * What produced the tx, for a client that sends an idempotency key as `txId`:
   * `blake3:<64 hex>` of the command input (op kinds and canonical args, before they were
   * resolved against a snapshot). A retry rebuilds `ops` against a newer head (positions
   * move; the stored tx is rebased), so `ops` cannot tell a retry from another command;
   * this can. The store refuses a `txId` it holds with another `argsHash`
   * (`IDEM_KEY_REUSED`). Stored with the record, so every server that imported it checks.
   */
  argsHash?: string;
  author: string;
  baseRev: number;
  branch: string;
  minSchemaVersion?: number;
  ops: Op[];
  schemaVersion: number;
  /**
   * The rev the write's author last read on `branch` (arch D41, #303); `baseRev` stays the
   * head the tx was applied to. Stored as stamped. A write that carries it is to be judged
   * over `(min(seenRev, baseRev), head]` against other authors' records and never remapped
   * (until that judgment lands, nothing reads it). A rebase keeps it (the same write); a
   * record a history planner makes (undo, redo, rollback, merge, pick, revert) has none.
   * Absent: not written, so records keep their bytes.
   */
  seenRev?: number;
  /**
   * The undo stack an `undo` or `redo` record acts on (`agent:<role>:<session>`), only when
   * it differs from its author's own stack key: a rollback recorded as the person acting
   * (arch D44, #309). Only the server sets it. Absent: not written.
   */
  stack?: string;
  /**
   * Reserved for the identity seam (arch D44, D53): the person the record was written by, a
   * subject id (`fin_core::subject_id_ok`). Absent means the owner, before and after. The
   * open core never writes it.
   */
  subject?: string;
  txId: string;
  via?: Via;
}
/**
 * One command as `plugin.commands` lists it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginCommandInfo".
 */
export interface PluginCommandInfo {
  /**
   * The manifest's old names of the command (#550), bare: a live one runs it with a
   * `deprecated` notice, a retired one answers `COMMAND_RETIRED` (#727). Omitted when none.
   */
  aliases?: CommandAlias[];
  args: SchemaSubset;
  /**
   * The command's name in its manifest.
   */
  command: string;
  /**
   * The registry name, `plugin:<id>/<command>` (the name 7B's command rules match).
   */
  name: string;
  /**
   * `<id>@<version>` of the enabled plugin that serves it.
   */
  plugin: string;
  /**
   * Its timeout in seconds (the manifest's, 10 when absent, at most 60).
   */
  timeoutS: number;
  /**
   * A message key in the plugin's `en` catalogue.
   */
  title: string;
  /**
   * Whether it returns a transaction (running it needs `project.write`).
   */
  writes: boolean;
}
/**
 * `plugin.commands`: `digest` is the BLAKE3 of the canonical JSON of `commands`, so a client
 * caches the list per server and digest.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginCommandList".
 */
export interface PluginCommandList {
  commands: PluginCommandInfo[];
  digest: string;
}
/**
 * `plugin.command.run`'s request: the ordinary path of the console, agents and `fin`. It never
 * carries an action reference, gesture inputs or a confirmation token (`deny_unknown_fields`
 * refuses them): a surface write is `plugin.ui.act` (plan 8K Task 10).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginCommandRunRequest".
 */
export interface PluginCommandRunRequest {
  args?: unknown;
  /**
   * A branch name, id or `name#id`; `main` when absent.
   */
  branch?: string;
  /**
   * What the caller's editor shows (arch D50), handed to the plugin with the run
   * ([`CommandRun::client_context`](super::CommandRun)). Context only: it names no target, and
   * a surface write never sends one here (its record holds the viewer's, plan 8K Task 10).
   */
  clientContext?: CommandClientContext;
  /**
   * Validate the returned transaction against the snapshot the plugin saw; commit nothing.
   */
  dryRun?: boolean;
  /**
   * `plugin:<id>/<command>`.
   */
  name: string;
  projectId: string;
  /**
   * The generation `seenRev` was read at (#690), judged as a `tx.commit`'s: a person's `fin`
   * sends its file cursor's own; without one the server takes the pinned snapshot's. Ignored
   * with an `agent` or `mcp` invoker's `seenRev`.
   */
  seenGeneration?: SeenGeneration;
  /**
   * The rev the invoker last read on the branch (arch D41): a person's `fin` sends its own;
   * for an `agent` or `mcp` invoker the server uses the cursor it keeps and ignores this.
   */
  seenRev?: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginCommandRunResult".
 */
export interface PluginCommandRunResult {
  /**
   * The size in bytes of the `truncated` data's scrubbed JSON.
   */
  bytes?: number;
  /**
   * A data command's value: as the plugin returned it to a person; path-scrubbed for an agent
   * caller (`agent`, `mcp`, or any caller from an agent's process; spec fc §6.3 M2), and absent
   * when it was larger than the inline limit (16 KiB of scrubbed JSON), `spilled` or
   * `truncated` then standing for it (M3).
   */
  data?: unknown;
  /**
   * The host's notice when the call named the command by a live alias (#727, arch D54, as
   * `fin`'s own answers say it): the spelling used and the current name. Never the plugin's.
   */
  deprecated?: CommandDeprecated;
  /**
   * A conflict's `CONFLICT` details as fin-store gave them (arch D41, #634): `seen` for a write
   * judged from its `seenRev`, `conflicts` each naming the record that refused it (`since`),
   * so `fin plugin run` names the other author as an edit's refusal does.
   */
  details?: unknown;
  /**
   * A dry run: nothing was committed.
   */
  dryRun?: boolean;
  /**
   * The proposed ops (dry run, conflict, a transaction with no ops: `[]`).
   */
  ops?: Op[];
  outcome: CommandOutcome;
  /**
   * The committed revision; for a dry run, a conflict or a transaction with no ops, the
   * revision the plugin saw.
   */
  rev?: number;
  /**
   * An agent caller's scrubbed `data` over the inline limit, written to its session's
   * workspace (M3): the file, relative to the workspace, and its size.
   */
  spilled?: SpilledData;
  /**
   * An agent caller's scrubbed `data` over the inline limit with no session workspace to
   * spill it to (an MCP client, a credential with no session) or a full one: always `true`,
   * `bytes` its size.
   */
  truncated?: boolean;
  /**
   * The committed transaction's id (accepted, rebased).
   */
  txId?: string;
}
/**
 * `data` spilled to the caller's session workspace (spec fc §6.3 M3, 8J Task 3).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SpilledData".
 */
export interface SpilledData {
  /**
   * Its size in bytes.
   */
  bytes: number;
  /**
   * The file, relative to the session's workspace (`plugin-data/<command>-<job>.json`).
   */
  file: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginContext".
 */
export interface PluginContext {
  /**
   * The host-API feature ids this host has (arch D39, #300), sorted; none from a host built
   * before them. A plugin asks with the SDKs' `has_feature` / `hasFeature`.
   */
  features?: FeatureId[];
  /**
   * The permissions granted to this plugin (the job's rights are the invoker's
   * intersected with these, checked by the host on every call).
   */
  grants: Permission[];
  /**
   * The handles this job may use (a subset of the process's roots), by their text
   * (`pkg`, `tmp`, `data` with `fs pluginData`, `model:<id>`, …): arch D46, #312. A file is
   * `{handle, path}`; no host path reaches a plugin.
   */
  handles: {
    [k: string]: HandleInfo;
  };
  /**
   * The host API the running host implements.
   */
  hostApi: string;
  limits: CallLimits;
  /**
   * The invoker's locale (a BCP 47 tag) for plugin-facing text.
   */
  locale: string;
  plugin: PluginRefFull;
  /**
   * The host runtimes this job may load, by name (`onnxruntime`); none until 8C serves
   * analyzers.
   */
  runtimes?: {
    [k: string]: RuntimeInfo;
  };
}
/**
 * A plugin at one version.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginRefFull".
 */
export interface PluginRefFull {
  id: PluginId;
  version: string;
}
/**
 * A host runtime a job may load (`PluginContext.runtimes`; its root is the handle
 * `runtime:<name>`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RuntimeInfo".
 */
export interface RuntimeInfo {
  /**
   * Its version (part of every recipe's runtime class for ONNX Runtime).
   */
  version: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginData".
 */
export interface PluginData {
  dir: string;
  /**
   * `fs pluginData readWrite` (otherwise read-only).
   */
  write: boolean;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginError".
 */
export interface PluginError {
  code: string;
  details?: {
    [k: string]: unknown;
  };
  fix?: string;
  message: string;
}
/**
 * One file of a plugin job: its envelope `name`, the handle it lives under (`in` or `out`)
 * and its path relative to that handle's root (empty for a directory grant of the whole
 * root).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFile".
 */
export interface PluginFile {
  /**
   * The size the host created it at; absent for a file written by `prepare` and for
   * directories.
   */
  bytes?: number;
  handle: string;
  mode: FileMode;
  name: string;
  path: string;
}
/**
 * An import's commit as `plugin.file.run` answers it: a command run's answer less what only a
 * command's data and a conflict carry (a conflict is the error `CONFLICT`, with the store's
 * details).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileImported".
 */
export interface PluginFileImported {
  /**
   * A dry run: nothing was committed.
   */
  dryRun?: boolean;
  /**
   * The proposed ops (a dry run, an empty transaction: `[]`).
   */
  ops?: Op[];
  /**
   * `accepted` (committed on the revision the plugin saw), `rebased` (the branch had moved
   * on and fin-core rebased it), or `data` (a dry run validated its transaction, or the
   * transaction had no ops: nothing was committed).
   */
  outcome: CommandOutcome;
  /**
   * The committed revision; for a dry run or an empty transaction, the revision the plugin saw.
   */
  rev?: number;
  /**
   * The committed transaction's id: the job's.
   */
  txId?: string;
}
/**
 * One file command as `plugin.file.list` lists it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileInfo".
 */
export interface PluginFileInfo {
  /**
   * The media types an import (or publish) takes; omitted for an export.
   */
  accepts?: string[];
  args: SchemaSubset;
  /**
   * The command's name in its manifest.
   */
  command: string;
  direction: FileDirection;
  /**
   * The registry name, `plugin:<id>/<command>`.
   */
  name: string;
  /**
   * `<id>@<version>` of the enabled plugin that serves it.
   */
  plugin: string;
  /**
   * The media types an export makes; omitted for an import (or publish).
   */
  produces?: string[];
  /**
   * Its timeout in seconds (the manifest's, 600 when absent, at most 3,600).
   */
  timeoutS: number;
  /**
   * A message key in the plugin's `en` catalogue.
   */
  title: string;
}
/**
 * `plugin.file.list`: `digest` is the BLAKE3 of the canonical JSON of `commands`, so a client
 * caches the list per server and digest.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileList".
 */
export interface PluginFileList {
  commands: PluginFileInfo[];
  digest: string;
}
/**
 * `plugin.file.run`'s request.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFileRunRequest".
 */
export interface PluginFileRunRequest {
  args?: unknown;
  /**
   * A branch name, id or `name#id`; `main` when absent.
   */
  branch?: string;
  /**
   * An import: validate the returned transaction against the snapshot the plugin saw and
   * commit nothing. `true` is refused for an export, which has no dry run; `false` is the default.
   */
  dryRun?: boolean;
  /**
   * An import's file: a location on the server (relative to the project folder or absolute;
   * an agent's only under its workspace). Required for an import, refused for an export.
   */
  from?: string;
  /**
   * `plugin:<id>/<command>`.
   */
  name: string;
  /**
   * An export's folder for its files (a person's; absolute or relative to the project
   * folder); the shared exports folder when absent. Refused for an import. Naming one
   * takes `project.write`, as `media.render`'s `out` does; an export without `out` needs
   * `project.read` only.
   */
  out?: string;
  projectId: string;
}
/**
 * The plugins a profile offers (§4.7): only those it lists, or all except them. Each entry is
 * `@publisher/*` or a plugin id; exactly one of the two is set (an explicit `null` is a schema
 * error, never read as absent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginFilter".
 */
export interface PluginFilter {
  except?: string[];
  only?: string[];
}
/**
 * Everything a registry signs about one plugin.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginInfo".
 */
export interface PluginInfo {
  /**
   * In-scope advisories that apply to at least one listed version.
   */
  advisories: SignedAdvisory[];
  id: string;
  registryId: string;
  /**
   * Every version, yanked ones included, oldest first.
   */
  versions: VersionInfo[];
}
/**
 * An advisory with the role that signed it. It answers as [`AdvisoryAnswer`]: the signed
 * file's `versions` range is `versionRange` there (#571).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SignedAdvisory".
 */
export interface SignedAdvisory {
  action: AdvisoryAction;
  id: string;
  /**
   * The plugin id, `@publisher/name`.
   */
  plugin: string;
  severity: Severity;
  /**
   * `targets` for registry-wide advisories, else the publisher.
   */
  signedBy: string;
  summary: string;
  url?: string;
  /**
   * A semver range of affected versions.
   */
  versionRange: string;
}
/**
 * One published version.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VersionInfo".
 */
export interface VersionInfo {
  bytesUnpacked: number;
  hostApi: string;
  kind: PluginKind | string;
  length: number;
  license: string;
  manifestSha256: string;
  /**
   * Set when this host cannot use the version (#652); install refuses it.
   */
  needsNewerHost?: NeedsNewerHost;
  /**
   * The signed Node range of a node plugin, absent for any other runtime (#535).
   */
  node?: string;
  permissionsDigest: string;
  platforms: (Platform | string)[];
  /**
   * The signed `requires` (sorted), absent for a legacy package (#428).
   */
  requires?: FeatureId[];
  sha256: string;
  /**
   * The target name, its signed length and SHA-256.
   */
  target: string;
  version: string;
  yanked: boolean;
}
/**
 * A code plugin's process (sp8 §16.1, plan 7C Decisions 9 and 21).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginInput".
 */
export interface PluginInput {
  /**
   * The call's or job's directory: `in/` is read-only, `out/` writable.
   */
  callDir: string;
  /**
   * GPU device nodes; empty without the `gpu` grant. Never `/dev/dri/card*`.
   */
  gpu?: DeviceRule[];
  home: string;
  /**
   * A helper's files of its job read, one rule per file (a codec helper's source and its
   * request ring; `spawner/grants/helper.rs`). Linux only, as the worker profile's helper.
   */
  jobRead?: string[];
  /**
   * A helper's files of its job written (a codec helper's reply ring).
   */
  jobWrite?: string[];
  /**
   * The manifest's declared memory need (default 2 GiB, at most 16 GiB; sp8 §3.3).
   */
  memoryBytes?: number;
  /**
   * The model files the manifest names.
   */
  models?: string[];
  /**
   * ONNX Runtime's library.
   */
  onnxRuntime?: string;
  /**
   * The per-project plugin data directory, when the manifest is granted `fs pluginData`.
   */
  pluginData?: PluginData;
  /**
   * The runtime: finisherd's Node or the Electron framework, for `node` plugins.
   */
  runtime?: string[];
  serverData: string;
  /**
   * The plugin's package directory (read-only): inside `<serverData>/plugins/store/`, or a
   * `@dev` row's own folder outside server data (sp8b Task 16).
   */
  storeDir: string;
  /**
   * System libraries and frameworks (`/usr/lib`, `/lib`, `/System/Library`, `System32`).
   */
  system?: string[];
  /**
   * A private temporary directory.
   */
  tmp: string;
}
/**
 * The plugin-facing `start`: the job (its `extra` the plugin context, opaque here), its
 * limits and its files by handle. Decodes leniently (a newer host's field is ignored).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginStart".
 */
export interface PluginStart {
  files?: PluginFile[];
  job: StartJob;
  limits: Limits;
}
/**
 * One plugin's UI contributions as served.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUi".
 */
export interface PluginUi {
  /**
   * `@<publisher>/<name>`.
   */
  id: string;
  /**
   * The `ui.*` kinds `ui` holds, in the kind table's order.
   */
  kinds: ContributionKind[];
  /**
   * The manifest's `contributes.ui`, less what was skipped.
   */
  ui: UiContributions1;
  version: string;
}
/**
 * `contributes.ui`: the UI contributions by surface.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiContributions".
 */
export interface UiContributions1 {
  /**
   * Kind `ui.editors`.
   */
  editors?: UiEditor[];
  /**
   * Kind `ui.handles`.
   */
  handles?: UiHandle[];
  /**
   * Kind `ui.inspectors`.
   */
  inspectors?: Inspector[];
  /**
   * Kind `ui.keybindings`.
   */
  keybindings?: Keybinding[];
  /**
   * Kind `ui.keymaps`.
   */
  keymaps?: Keymap[];
  /**
   * Kind `ui.layouts`.
   */
  layouts?: LayoutContribution[];
  /**
   * Kind `ui.menus`.
   */
  menus?: MenuEntry[];
  /**
   * Timeline and preview overlays (kind `ui.overlays`), and clip overlays (kind
   * `ui.overlays.clip`).
   */
  overlays?: UiOverlays;
  /**
   * Kind `ui.panels`.
   */
  panels?: UiPanel[];
  /**
   * Kind `ui.railItems`.
   */
  railItems?: RailItem[];
  /**
   * Status items, badges, toasts and panes (kind `ui.surfaces`), and conversation cards
   * (kind `ui.surfaces.cards`).
   */
  surfaces?: UiSurfaces;
  /**
   * Kind `ui.themes`.
   */
  themes?: ThemeContribution[];
  /**
   * Kind `ui.tools`.
   */
  tools?: Tool[];
}
/**
 * `plugin.ui.act {actionRef, inputs?}`: runs the action `actionRef` names, as the server's
 * record of it says, with the gesture inputs it declares. No `via`, arguments, project, branch,
 * instance or card: they come from the record.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiActRequest".
 */
export interface PluginUiActRequest {
  actionRef: string;
  inputs?: {
    [k: string]: unknown;
  };
}
/**
 * The references `plugin.ui.actions` minted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiActions".
 */
export interface PluginUiActions {
  actions: UiActionRef[];
}
/**
 * One action of a rendered surface and its reference: `pointer` is the JSON pointer of the element
 * (a button, drop, tool's commit, menu entry, keybinding or card button) in the plugin's
 * `contributes.ui`, `items` the item index of each list it sits in, outermost first. `inputs`
 * names the gesture inputs a write from it may send (a field's pointer into the command's
 * arguments, a tool's geometry, a menu entry's or tool's context-bound argument, a drop's
 * `drop`); nothing else is accepted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiActionRef".
 */
export interface UiActionRef {
  actionRef: string;
  /**
   * The plugin's command it runs, by its manifest name.
   */
  command: string;
  inputs?: string[];
  items?: number[];
  pointer: string;
}
/**
 * `plugin.ui.actions {projectId, branch?, plugin, clientContext?}`: references for the
 * plugin's menu entries, tools' commits and keybindings on that branch, for this connection.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiActionsRequest".
 */
export interface PluginUiActionsRequest {
  branch?: string;
  clientContext?: CommandClientContext;
  plugin: string;
  projectId: string;
}
/**
 * A conversation card: the plugin, its command, the result as JSON text and its buttons'
 * references.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiCard".
 */
export interface PluginUiCard {
  actions: UiActionRef[];
  command: string;
  documentJson: string;
  plugin: string;
}
/**
 * `plugin.ui.card {projectId, branch?, job, clientContext?}`: the conversation card of a command
 * run (`job`, a `plugin.command` job whose command has a card), its result as the card's state
 * document and references for its buttons, minted with the origin of whoever ran the command.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiCardRequest".
 */
export interface PluginUiCardRequest {
  branch?: string;
  clientContext?: CommandClientContext;
  job: string;
  projectId: string;
}
/**
 * A confirmation of a write from an action reference.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiConfirmRef".
 */
export interface UiConfirmRef {
  actionRef: string;
  token: string;
}
/**
 * A confirmation of a write from a panel instance (plan 8K Task 17's).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiConfirmInstance".
 */
export interface UiConfirmInstance {
  instance: string;
  token: string;
}
/**
 * `plugin.ui.contributions {projectId}`'s answer.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiContributions".
 */
export interface PluginUiContributions {
  /**
   * BLAKE3 (hex) of the answer's canonical JSON without it: equal answers, equal digests.
   */
  digest: string;
  /**
   * The offered plugins with a UI contribution the client can show, by id.
   */
  plugins: PluginUi[];
  /**
   * What was left out for this client: the kinds and tools cut, plugin by plugin, then the
   * layouts' docked surfaces.
   */
  skipped: UiSkipped[];
}
/**
 * One surface left out.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiSkipped".
 */
export interface UiSkipped {
  gesture?: Gesture;
  kind?: ContributionKind;
  layout?: string;
  /**
   * The plugin whose contribution was cut.
   */
  plugin: string;
  reason: UiSkipReason;
  /**
   * What was left out: the kind (`ui.tools`), a tool or surface ref (`@pub/name:<id>`), or the
   * reference a layout docks.
   */
  surface: string;
  tool?: string;
}
/**
 * The project's surfaces-edit records.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiEditList".
 */
export interface PluginUiEditList {
  records: UiEditRecord[];
}
/**
 * One plugin whose surfaces may edit the project unconfirmed: who allowed it, and when (ms).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiEditRecord".
 */
export interface UiEditRecord {
  plugin: string;
  setAt: number;
  setBy: string;
}
/**
 * `plugin.ui.edit.list {projectId}` (a person's).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiEditListRequest".
 */
export interface PluginUiEditListRequest {
  projectId: string;
}
/**
 * `plugin.ui.edit.set {projectId, plugin, allow}` (a person's): "let this plugin's surfaces
 * edit this project", set or cleared.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiEditSetRequest".
 */
export interface PluginUiEditSetRequest {
  allow: boolean;
  plugin: string;
  projectId: string;
}
/**
 * `plugin.ui.render` (a person's client, when a surface becomes visible or a declared
 * dependency changes): `plugin`'s `surface` on `projectId`'s `branch` (`main` when absent), with
 * the host context the client holds (`context`, path → value; the server keeps only what the
 * surface declares, [`render_context`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiRenderRequest".
 */
export interface PluginUiRenderRequest {
  branch?: string;
  /**
   * What the client's editor shows (arch D50): kept in the record of each action the render
   * mints and handed to the command a write from it runs (plan 8K Task 10).
   */
  clientContext?: CommandClientContext;
  context?: {
    [k: string]: unknown;
  };
  /**
   * The plugin's id (`@publisher/name`).
   */
  plugin: string;
  projectId: string;
  /**
   * The reveal this render opens (`PluginUiStreamItem::Reveal`'s `reveal`, 8K Task 9): sent to
   * this connection for this project, branch, plugin and surface, checked again now, and its
   * ids reach the render.
   */
  reveal?: string;
  /**
   * The surface's `id`.
   */
  surface: string;
}
/**
 * The answer: the state document as its JSON text (`documentJson`), absent for a surface that
 * declares no `state` (its content is host context alone, and no plugin process runs for it).
 * The document is the plugin's own shape (its surface's `state` schema, an object, at most
 * 64 KiB), which the output conventions cannot type as a value, so it travels as text the
 * client parses.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiRenderResult".
 */
export interface PluginUiRenderResult {
  /**
   * A reference for each action of the surface's tree as rendered (plan 8K Task 10): a write
   * from it is `plugin.ui.act` of its reference. Omitted when the tree has none.
   */
  actions?: UiActionRef[];
  documentJson?: string;
}
/**
 * `plugin.ui.reveal` (fc §5.15): `plugin`'s `surface` revealed to the people viewing
 * `projectId`'s `branch`, bound to the caller's reach there. An agent's call meets the command
 * rules (`plugin:<id>/reveal:<surface>`, M5, M6) and is only ever a suggestion.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiRevealRequest".
 */
export interface PluginUiRevealRequest {
  args?: {
    [k: string]: RevealArg;
  };
  branch: string;
  /**
   * The plugin's id (`@publisher/name`).
   */
  plugin: string;
  projectId: string;
  surface: string;
}
/**
 * `plugin.ui.subscribe` (a person's client, `project.read`): the plugin UI events of `projectId`
 * while the client views `branch`; `plugin.ui.subscribe.update` moves it to another branch.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PluginUiSubscribeRequest".
 */
export interface PluginUiSubscribeRequest {
  branch: string;
  projectId: string;
}
/**
 * What the preflight decides from (Decision 9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreflightFacts".
 */
export interface PreflightFacts {
  /**
   * The cached `media.capabilities` answer (v2); absent: the static tables.
   */
  caps?: MediaCapabilities;
  destination: DestinationFact;
  /**
   * What `finisherd` knows about the range's layers without rendering (6D's template-check
   * verdicts and the like), each classed by `export::severity`.
   */
  layers?: LayerFact[];
  /**
   * The OS the export runs on (this build's when absent): what the static tables hold.
   */
  os?: Os;
  /**
   * Assets with a proxy in the cache: never used by an export, named in its refusal.
   */
  proxies?: string[];
  purpose: RenderPurpose;
  /**
   * `renderFacts` at the rev the job will render.
   */
  render: RenderFacts;
  /**
   * The resolved template (first-party, or a content pack's, copied in).
   */
  template: FormatTemplate;
}
/**
 * What `renderFacts` answers for `[from, to)` of a timeline at `rev`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderFacts".
 */
export interface RenderFacts {
  branch: string;
  codecs: CodecFact[];
  originals: OriginalFact[];
  range: RangeFacts;
  refs: RangeRefs;
  /**
   * The timeline's resolution at `rev`: the preflight's output size and frame fit
   * (`export::fit`).
   */
  resolution: Resolution;
  /**
   * The rev the facts were read at: the head when none was asked for.
   */
  rev: number;
  /**
   * Each Lottie graphic item's raster bound (Task 19, `export::template_sides`), in the
   * order met; omitted when empty, so a range without templates keeps its bytes.
   */
  templates?: TemplateBound[];
  timeline: string;
  /**
   * The `txHash` of the record at `rev` (absent at rev 0): the rev alone does not name a
   * state, since an import rewind can give the same seq to another record (4B).
   */
  txHash?: string;
}
/**
 * The range and its frame and sample counts (`jobs::RenderRange`), with the timeline's end.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeFacts".
 */
export interface RangeFacts {
  /**
   * The timeline's end.
   */
  end: Rational;
  firstSample: number;
  frames: number;
  from: Rational;
  /**
   * The timeline's rate (every template's, spec §9.2).
   */
  rate: Rational;
  samples: number;
  to: Rational;
}
/**
 * What `[from, to)` of a timeline reaches (see the module doc).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeRefs".
 */
export interface RangeRefs {
  /**
   * Every asset an item in the range draws or sounds, through nested timelines.
   */
  assets: string[];
  /**
   * The most track matte composites one instant of the range makes; omitted when 0.
   */
  composites?: number;
  /**
   * The sha256s of the faces the range's caption blocks are measured and drawn with.
   */
  fonts: string[];
  items: RangeItem[];
  /**
   * Each track a folded mask list reads, with the items it holds under the reader (arch
   * D47); omitted when empty.
   */
  mattes?: RangeMatte[];
  /**
   * The transitions of a kind this build does not draw or mix (a pack's, arch D47, until
   * 8H) whose window meets the range on a drawn or a sounding track, through nested
   * timelines, once each, in the order met; built-ins are left out. Omitted when empty, so a
   * range without one keeps its bytes.
   */
  transitions?: RangeTransition[];
  /**
   * The caption blocks in the range that do not measure, in the order met.
   */
  unmeasured: UnmeasuredCaption[];
}
/**
 * An item the range reaches, with the assets it reaches itself, sorted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeItem".
 */
export interface RangeItem {
  assets: string[];
  item: string;
  kind: ItemKind;
  /**
   * Its enabled mask list entries, in order (arch D47); omitted when none.
   */
  masks?: RangeMask[];
  /**
   * A Lottie graphic's raster bound over the range (6E Task 19, [`RangeRaster`]); omitted
   * for every other kind.
   */
  raster?: RangeRaster;
}
/**
 * One enabled entry of an item's mask list: its id, and the `matte` asset or the `track` it
 * reads (neither for a shape, or a kind this build does not know).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeMask".
 */
export interface RangeMask {
  mask: string;
  matte?: string;
  track?: string;
}
/**
 * A graphic item's raster facts over the range (see the module docs).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeRaster".
 */
export interface RangeRaster {
  fit: Fit;
  /**
   * The item is on a nested timeline (drawn into a group's target, not the output);
   * omitted when false.
   */
  nested?: boolean;
  /**
   * The resolution of the timeline the item is on (its frame).
   */
  resolution: Resolution;
  /**
   * `S` in [`SCALE_UNIT`]s, rounded up: the largest `max(|sx|, |sy|)` of its transform's
   * scale over the span, through every visit in the range.
   */
  scale: number;
}
/**
 * A track a folded mask list reads: the reading `item`, its entry (`mask`), the `track`, and
 * the items that track holds over the reader's part of the range, once each, in the order met.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeMatte".
 */
export interface RangeMatte {
  item: string;
  items: string[];
  mask: string;
  track: string;
}
/**
 * A transition in the range that this build does not draw: its id, kind and cut.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RangeTransition".
 */
export interface RangeTransition {
  /**
   * The outgoing item, then the incoming one.
   *
   * @minItems 2
   * @maxItems 2
   */
  between: [string, string];
  id: string;
  kind: TransitionKindName;
}
/**
 * A caption block in the range without a layout: why, and the font keys concerned.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UnmeasuredCaption".
 */
export interface UnmeasuredCaption {
  item: string;
  keys: string[];
  reason: UnmeasuredReason;
}
/**
 * A graphic item's raster bound in the render facts (see the module docs).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateBound".
 */
export interface TemplateBound {
  /**
   * The template asset.
   */
  asset: string;
  height: number;
  item: string;
  /**
   * The item is on a nested timeline (its frame is a group target); omitted when false.
   */
  nested?: boolean;
  /**
   * The resolution of the timeline the item is on.
   */
  resolution: Resolution;
  /**
   * `fit × S` in `SCALE_UNIT`s (millionths), rounded up.
   */
  scale: number;
  /**
   * The template's composition size (its `LottieInfo`; whole pixels, as the worker reads it).
   */
  width: number;
}
/**
 * What the preflight answers: empty refusals means the export may be submitted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreflightReport".
 */
export interface PreflightReport {
  refusals: CoreError[];
  warnings: CoreError[];
}
/**
 * One rendered frame of a `media.previewFrames`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreviewFrame".
 */
export interface PreviewFrame {
  at: Rational;
  /**
   * The WebP's size in bytes (6F Owner question 6 (a): bytes and time per frame).
   */
  bytes: number;
  /**
   * The entry's file (lossless WebP).
   */
  file: string;
  height: number;
  /**
   * The cache entry the frame is in.
   */
  key: string;
  notices?: LookNotice[];
  /**
   * The plan's BLAKE3 (lowercase hex).
   */
  plan: string;
  proxyFallbacks?: LookProxyFallback[];
  /**
   * Decode, composite and readback of this frame, in microseconds (the WebP encode excluded).
   */
  renderMicros: number;
  source: LookSource;
  width: number;
}
/**
 * One planned frame: its plan hash, cache key, size and file name.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreviewFramePlan".
 */
export interface PreviewFramePlan {
  at: Rational;
  /**
   * The entry's one file.
   */
  file: string;
  height: number;
  key: string;
  /**
   * The selection, normalised; absent for a full frame.
   */
  layers?: string[];
  /**
   * The plan's BLAKE3 (lowercase hex).
   */
  plan: string;
  width: number;
}
/**
 * What `mediaPreviewFramesPlan` (fin-node) is asked: one frame before its job is submitted.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreviewFramePlanRequest".
 */
export interface PreviewFramePlanRequest {
  /**
   * The snapshot's assets: id → content fingerprint.
   */
  assets: {
    [k: string]: string;
  };
  at: Rational;
  /**
   * The selection, as the request gave it (normalised here).
   */
  layers?: string[];
  maxSide: number;
  /**
   * The plan at `at` exactly as `eval.frame` answers it (its compact JSON).
   */
  planJson: string;
}
/**
 * `media.previewFrames` v1: frames of `timeline` at each time of `at`, each into the cache
 * entry `out/<keys[i]>/`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreviewFramesParams".
 */
export interface PreviewFramesParams {
  /**
   * Distinct timeline times in seconds (not negative), 1 to [`PREVIEW_MAX_TIMES`] of them.
   */
  at: Rational[];
  branch?: string;
  /**
   * The cache key of each frame, in `at` order, as the host planned it.
   */
  keys: string[];
  /**
   * Draw these items alone on transparent black (sorted, distinct, 1 to
   * [`PREVIEW_MAX_LAYERS`]); every layer when absent. Top-level layers only: an item inside a
   * nested timeline is not selectable (select its group item instead). A video layer's
   * straight-alpha raster clips where its source is out of gamut (RGB above 1.0).
   */
  layers?: string[];
  /**
   * The longest side drawn, 1 to [`PREVIEW_MAX_SIDE`]: the timeline's resolution fitted
   * inside, never enlarged ([`preview_size`]).
   */
  maxSide: number;
  /**
   * One sample per time, as `media.look`'s: `prepare` hands them to the worker as
   * `extra.planSamples`; a submitter leaves them out.
   */
  planSamples?: PlanSample[];
  /**
   * The project, branch and rev the host planned from (the kind's `dedupe` and `prepare`).
   */
  projectId?: string;
  rev?: number;
  timeline: string;
}
/**
 * What `media.previewFrames` v1 answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PreviewFramesResult".
 */
export interface PreviewFramesResult {
  adapter: GpuAdapter;
  /**
   * In `at` order.
   */
  frames: PreviewFrame[];
  /**
   * Every frame's, in `at` order (the selected layers' only, for a layer-only render).
   */
  skipped: LookSkipped[];
  stats: LookStats;
}
/**
 * `settings.json` `privacy` (Decision 8). Absent keys fall through to the defaults; unknown
 * keys are ignored.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PrivacySettings".
 */
export interface PrivacySettings {
  diagnostics?: Switch;
  /**
   * The size cap in MiB over the files and blobs, 16–4096 (default 128).
   */
  maxMiB?: number;
  /**
   * The age cap in days, 1–365 (default 30).
   */
  retentionDays?: number;
  /**
   * The agent-trace store's size cap in MiB, 64–65536 (default 2048).
   */
  tracesMaxMiB?: number;
  /**
   * The agent-trace store's age cap in days, 1–365 (default 90; sp7 §12.1).
   */
  tracesRetentionDays?: number;
  training?: Switch;
}
/**
 * `media.probeDeep` v1: probe `asset`, whose content is `fingerprint`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProbeDeepParams".
 */
export interface ProbeDeepParams {
  asset: string;
  /**
   * The branch whose head names the asset (`main` when absent). Host only.
   */
  branch?: string;
  capsDigest?: string;
  display?: Size;
  /**
   * The asset's fingerprint as the submitter saw it. The manifest's must equal it, else the
   * job fails `ASSET_CHANGED` (the model changed between the request and the run).
   */
  fingerprint: string;
  /**
   * The project the asset is in. Only the host reads it (`prepare` writes the manifest
   * from it); the worker works from the job directory.
   */
  projectId?: string;
  /**
   * The worker's `RENDER_VERSION` and a digest of its capability report, which with the
   * fingerprint make the job's identity (`dedupe`): another decoder set probes again.
   * Host only.
   */
  renderVersion?: number;
}
/**
 * What `media.probeDeep` v1 answers. `backend`, `class`, `hw` and `firstFrame` are present
 * exactly when `decodable`; otherwise `failure` says why.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProbeDeepResult".
 */
export interface ProbeDeepResult {
  asset: string;
  /**
   * The decoder's backend (`dav1d`, `videotoolbox`, …), a `fin_media::backend::BACKENDS`
   * name.
   */
  backend?: string;
  class?: VendorClass;
  /**
   * The video track's codec.
   */
  codec: VideoCodec;
  /**
   * The first frame decoded.
   */
  decodable: boolean;
  failure?: ProbeFailure;
  fingerprint: string;
  firstFrame?: FirstFrame;
  hdr?: HdrInfo;
  hdrSource?: HdrSource;
  /**
   * The frame was decoded on hardware.
   */
  hw?: boolean;
  media?: JobMedia;
}
/**
 * Why the first frame did not decode: the decoder's error code and message (a codec nothing
 * on this machine decodes is `CODEC_UNAVAILABLE`; a bitstream the decoder refused is
 * `DECODE_FAILED` or `MEDIA_CORRUPT`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProbeFailure".
 */
export interface ProbeFailure {
  code: string;
  details?: unknown;
  message: string;
}
/**
 * A named, switchable fragment of customisation (§4.7), `@publisher/name:<name>`. It applies
 * inside the layer that defines it and only fills in what that layer does not set.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProfileContribution".
 */
export interface ProfileContribution {
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
   */
  name: string;
  names?: {
    [k: string]: {
      [k: string]: string;
    };
  };
  /**
   * Narrows what plugins offer; never grants, enables or stops a hook.
   */
  plugins?: PluginFilter;
  /**
   * A message key in the `en` catalogue.
   */
  title: string;
  values?: {
    [k: string]: unknown;
  };
}
/**
 * `finisher.customise.json` (§4.6), applied only while the project is trusted for it
 * (`customiseHash`, 8I Task 8). Only `projectSettable` keys and aliases apply.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectCustomise".
 */
export interface ProjectCustomise {
  names?: {
    [k: string]: {
      [k: string]: string;
    };
  };
  plugins?: ProjectPlugins;
  /**
   * One more profile, applied in the `project` layer with the project's limits.
   */
  profile?: string;
  values?: {
    [k: string]: unknown;
  };
}
/**
 * What a project file says about plugins: it recommends and narrows, never installs or enables.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectPlugins".
 */
export interface ProjectPlugins {
  /**
   * Plugin ids not offered in this project (their hooks keep running).
   */
  disable?: string[];
  /**
   * Plugin ids offered as suggestions labelled as the project file's.
   */
  recommend?: string[];
}
/**
 * `project.snapshot`: one page of the call's project and branch at the job's pinned `rev`,
 * as canonical JSON (page 0 when absent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectSnapshot".
 */
export interface ProjectSnapshot {
  page?: number;
}
/**
 * One page of a snapshot; every page of one job has the same `rev`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectSnapshotPage".
 */
export interface ProjectSnapshotPage {
  /**
   * At most the context's `pageBytes` before base64 (768,000 from finisherd; never above
   * `PAGE_BYTES`).
   */
  bytesB64: string;
  page: number;
  pages: number;
  rev: number;
}
/**
 * `fin project status` (serialised camelCase).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectStatus".
 */
export interface ProjectStatus {
  /**
   * This server's beat in the project: its age and the last fencing check's trouble.
   */
  beat: BeatState;
  branches: BranchStatus[];
  /**
   * Pending compaction manifests, the last run, its last problem.
   */
  compaction: CompactionStatus;
  exportError?: CoreError | null;
  /**
   * Foreign files, relative to the project folder.
   */
  foreign: string[];
  /**
   * The last import pass's error (a record that cannot be applied, an unlistable folder).
   */
  importError?: CoreError | null;
  /**
   * The database's incarnation: with a branch's `generation`, what a caller passes to
   * commit against what it read (`Generation`). New whenever the database is rebuilt.
   */
  incarnation: string;
  /**
   * Unix ms of the last export that wrote a segment (this process).
   */
  lastExportMs?: number | null;
  /**
   * The branch leases by branch id ([`Store::lease_states`]): `main` always, and every
   * other branch this server holds, saw held or stale elsewhere, or lost (spec 4 §4.9.3
   * "Status").
   */
  leases: {
    [k: string]: LeaseState;
  };
  /**
   * Segments neither imported nor set aside yet (beyond a fork, behind a gap).
   */
  pending: string[];
  projectId: string;
  quarantine: QuarantineSummary;
  /**
   * The project's reason (`NEWER_FORMAT`, `OLD_LAYOUT`, `IMPORT_ERROR`, a fork or a conflict
   * copy scoped to `main`, …); a branch's own, its lease's included, is `branches[].readOnly`.
   */
  readOnly?: ReadOnly | null;
  /**
   * By branch id: the device each lease held here as a relay is held for (`relayFor`, spec
   * 4 §4.9.4); absent while no relay is held.
   */
  relays?: {
    [k: string]: string;
  };
  storage: StorageKind;
  storageWarning?: string | null;
  /**
   * Folder branch directories waiting for their `branch` record (never read-only).
   */
  unknownBranches: string[];
  /**
   * Missing predecessor segments (gaps): imported once they arrive.
   */
  waiting: string[];
  warnings: StatusWarning[];
}
/**
 * `project.view`: the `fin view` text of the call's branch, cut by the host to fit one envelope
 * line (786,432 JSON-encoded bytes on finisherd); not paged.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectView".
 */
export interface ProjectView {
  /**
   * `fin view --budget`.
   */
  budget?: number;
  /**
   * `fin view --range` (`2s..5s`, `2s..`, `..5s`).
   */
  range?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProjectViewText".
 */
export interface ProjectViewText {
  text: string;
}
/**
 * The proxy's audio track (recipe v2, 6C plan Task 20): the source's audio at 48 kHz in its
 * canonical layout (a mono source stays one channel), as Opus at 128 kb/s stereo or 64 kb/s
 * mono; its edit list presents exactly the source's samples after `priming`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyAudio".
 */
export interface ProxyAudio {
  /**
   * Bits a second.
   */
  bitrate: number;
  codec: ProxyAudioCodec;
  /**
   * The encoder's delay in samples (the edit list's media time, `dOps` pre-skip).
   */
  priming: number;
}
/**
 * Why a source's audio track is not in its proxy (6C Task 20 review): the decode's error code
 * (`CODEC_UNAVAILABLE`, `UNSUPPORTED_CONTAINER`, `MEDIA_LIMIT`, `MEDIA_CORRUPT`,
 * `DECODE_FAILED`). The mix reads `pcm48`, which reports the same failure as its own.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyAudioSkipped".
 */
export interface ProxyAudioSkipped {
  code: string;
}
/**
 * One move of the encode to another encoder (`ENCODER_HUNG`'s fallback, an encoder that did
 * not open), as the result records it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyFallback".
 */
export interface ProxyFallback {
  from: string;
  /**
   * `openFailed` or `hung`.
   */
  reason: string;
  to: string;
}
/**
 * `media.proxy` v1: a proxy of the source whose content is `fingerprint`, at `tier`, in
 * `codec`, which the cache knows as `key`. A batch kind of one item, the fingerprint.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyParams".
 */
export interface ProxyParams {
  /**
   * A project asset, through the job's `in/manifest.json` (the asset's fingerprint there
   * must equal `fingerprint`, else `ASSET_CHANGED`).
   */
  asset?: string;
  /**
   * What the host expects of the original's audio ([`source_audio`], part of the key).
   */
  audio: ProxySourceAudio;
  /**
   * The branch whose head names the asset (`main` when absent). Host only.
   */
  branch?: string;
  codec: ProxyCodec;
  /**
   * The vendor class the host expects the original's decoder to have (part of the key).
   */
  decoderClass: VendorClass;
  display?: Size;
  /**
   * A library file (the `proxy540` stage).
   */
  file?: ProxyLibraryFile;
  fingerprint: string;
  /**
   * The encoder may make a 540 proxy all-intra (Decision 8: measured at ≥ 8× real time by
   * the capability probe). Absent: a keyframe every 0.25 s.
   */
  intraOk?: boolean;
  /**
   * [`proxy_key`] of the fields above: where the host commits the entry. The worker writes
   * `out/<key>/` and fails `PLAN_MISMATCH {reason: cacheKey}` when the decoder it opened
   * gives another key.
   */
  key: string;
  /**
   * The project that asked (host only: `prepare` writes the manifest from its branch head,
   * `onSucceeded` commits the entry for it).
   */
  projectId?: string;
  tier: ProxyTier;
}
/**
 * What `media.proxy` v1 answers for its item (the fingerprint), as the job row stores it. The
 * stored shape never changes (#571): the wire names `decoder` `decoderName` and `size`
 * `dimensions` as a job view or a media answer leaves the server.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyResult".
 */
export interface ProxyResult {
  /**
   * The audio track; absent when the source has none or its audio could not be read (then
   * `audioSkipped` says why): the proxy is then video only.
   */
  audio?: ProxyAudio;
  /**
   * The source has an audio track the proxy does not carry, and why.
   */
  audioSkipped?: ProxyAudioSkipped;
  /**
   * The encoder's backend (`svt-av1`, `videotoolbox`, `mf-hw`, …) and its vendor class.
   */
  backend: string;
  /**
   * The entry's bytes (its files, `meta.json` not included).
   */
  bytes: number;
  class: VendorClass;
  codec: ProxyCodec;
  /**
   * The decoder's backend.
   */
  decoder: string;
  fellBack?: ProxyFallback[];
  /**
   * Proxy frames: the original's presented frames.
   */
  frames: number;
  key: string;
  /**
   * The proxy's coded size.
   */
  size: Size;
  tier: ProxyTier;
  toneMapped?: ToneMapped;
}
/**
 * `media.proxy.status`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyStatus".
 */
export interface ProxyStatus {
  asset: string;
  fingerprint: string;
  tiers: ProxyTierStatus[];
}
/**
 * One tier of `media.proxy.status`: its entry when the cache holds one, the job making it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ProxyTierStatus".
 */
export interface ProxyTierStatus {
  /**
   * The failed job's error code.
   */
  code?: string;
  codec?: ProxyCodec;
  job?: string;
  key?: string;
  /**
   * `ready` (in the cache), `making` (a job runs), `failed` (the last job failed) or
   * `none`.
   */
  state: string;
  tier: ProxyTier;
}
/**
 * What a purge removed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "PurgeReport".
 */
export interface PurgeReport {
  blobs: number;
  /**
   * Files deleted or rewritten (`filesTotal`).
   */
  filesTotal: number;
  /**
   * Entries (`removedTotal`).
   */
  removedTotal: number;
}
/**
 * The GPU a qualified encoder's check ran on, by PCI ids.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "QualifiedAdapter".
 */
export interface QualifiedAdapter {
  deviceId: number;
  vendorId: number;
}
/**
 * A hardware encoder the export chooser took because it passed this machine's check (6E
 * Task 31): what the host planned with, which the worker holds against its own facts before it
 * opens the encoder (the check's version, the adapter and the `envId` digest, recomputed live:
 * a driver or OS update since the check is a mismatch), and the measures the report names.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "QualifiedEncoder".
 */
export interface QualifiedEncoder {
  adapter?: QualifiedAdapter;
  backend: string;
  checkVersion: number;
  codec: VideoCodec;
  /**
   * The row's [`env_id`] the check was kept under (absent from an older plan: never opened).
   */
  envId?: string;
  psnr: number;
  ssim: number;
}
/**
 * What a rebuild did.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RebuildReport".
 */
export interface RebuildReport {
  /**
   * Where the old database was kept (`project.fdb.corrupt-<ts>`, or
   * `project.fdb.replaced-<ts>` after a manual rebuild).
   */
  corruptCopy?: string | null;
  /**
   * The project file's genesis does not describe the old database's rev 0 (that rev 0
   * was used).
   */
  genesisMismatch: boolean;
  /**
   * Why the import stopped early (it stopped where any open would).
   */
  importError?: CoreError | null;
  /**
   * Kept copies whose salvage could not read everything and that are not acknowledged:
   * never pruned (`Store::acknowledge_salvage`).
   */
  keptForRecovery: string[];
  /**
   * Of those, exported records the folder no longer yields (`MISSING_FROM_FOLDER`).
   */
  missingFromFolder: number;
  /**
   * What made the old database count as damaged (`corrupt`).
   */
  problem?: string | null;
  /**
   * `missing`, `corrupt`, `manual` or `seedDiffers`.
   */
  reason: string;
  /**
   * The head of `main` in the new database.
   */
  rebuiltThrough: number;
  /**
   * Records in the new database (`recordsTotal` on the wire, #571).
   */
  recordsTotal: number;
  /**
   * Everything in the old databases could be read.
   */
  salvageComplete: boolean;
  /**
   * What could not be read.
   */
  salvageErrors: string[];
  /**
   * Rows salvaged into quarantine: records the new database lacks (`SALVAGED`,
   * `MISSING_FROM_FOLDER`) and the old databases' own quarantine rows.
   */
  salvaged: number;
  /**
   * Earlier kept copies salvaged too.
   */
  salvagedCopies: string[];
  /**
   * The seq of the folder snapshot the rebuild was seeded from.
   */
  seededFromSnapshot?: number | null;
  /**
   * The checks of the new database that need no replay.
   */
  verify: VerifyReport;
}
/**
 * [`Store::verify`]: `ok` when every check is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "VerifyReport".
 */
export interface VerifyReport {
  checks: Check[];
  ok: boolean;
}
/**
 * One group of quarantined records ([`Store::recover_groups`](crate::Store::recover_groups)).
 *
 * - `id`: the first record's `txHash`, 12 hex digits (stable on every server);
 * - `records_branch`: the branch the records were on;
 * - `branch`, `fork_seq`, `fork_hash`: the fork `create` uses: an existing branch, the seq
 *   and its record; or, with `fork_group`, the branch that group makes (`branch` its name,
 *   `fork_hash` absent: its record is written then); none for a group that cannot be made
 *   for want of a fork (`NO_COMMON_HISTORY`);
 * - `records` (`recordsTotal` on the wire), `reasons`: how many, and per quarantine reason;
 *   `origin`: the first row's;
 * - `server` (`serverId` on the wire): the writer's server id (`unknown` when it cannot be
 *   told);
 * - `first_committed_at`: unix ms; `name`: the branch `create` makes (empty for a group
 *   that makes none: it has neither records with ops nor checkpoints, and its child groups
 *   fork where it does);
 * - `children`: the groups forking from it, or made by its `branch` records;
 * - `recoverable`, `problems`: why `create` leaves it whole (fix each, or dismiss it);
 * - `notes`: rows `create` leaves in quarantine while making the rest (`NAME_TAKEN`,
 *   `BRANCH_NOT_FOUND`, …; they come back as a group of their own), and copies whose source
 *   is not here (`SOURCE_NOT_FOUND`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RecoverGroup".
 */
export interface RecoverGroup {
  branch: string;
  children: string[];
  /**
   * Milliseconds since the Unix epoch (`fin`'s output conventions, #571).
   */
  firstCommittedAt: number;
  forkGroup?: string | null;
  forkHash?: string | null;
  forkSeq: number;
  id: string;
  name: string;
  notes: Conflict[];
  origin: string;
  problems: Conflict[];
  reasons: {
    [k: string]: number;
  };
  recordsBranch: string;
  recordsTotal: number;
  recoverable: boolean;
  serverId: string;
}
/**
 * [`Store::recover`](crate::Store::recover)'s answer: the groups as found (before `create`),
 * the branches made and every record written (`branch` records on the parents, the copies,
 * checkpoints, `branchSet` records), in order, for publishing; `imported`: quarantine rows
 * `import_dir` added or made current again, and `skipped_files` the files it did not read;
 * `dismissed`: rows `dismiss` set aside from listing and counting; `manual`: the procedure
 * for a read-only state recovery cannot lift by itself (`CHAIN_FORK`, `CONFLICT_COPY`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RecoverReport".
 */
export interface RecoverReport {
  committed: CommittedTx[];
  created: BranchView[];
  dismissed: number;
  dryRun: boolean;
  groups: RecoverGroup[];
  imported: number;
  manual?: string | null;
  skippedFiles: SkippedFile[];
}
/**
 * A file `import_dir` did not read: its path and why (`not a segment: …`, `another
 * project`, `too large: …`, `unreadable: …`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SkippedFile".
 */
export interface SkippedFile {
  path: string;
  reason: string;
}
/**
 * What a refresh found.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RefreshReport".
 */
export interface RefreshReport {
  /**
   * Whether the trusted set changed.
   */
  changed: boolean;
  rootVersion: number;
  /**
   * Roots newly trusted by this refresh.
   */
  rootsAdded: number;
  snapshotVersion: number;
  /**
   * Whole days the metadata is past its earliest expiry, when it is.
   */
  staleDays?: number;
  targetsVersion: number;
  timestampVersion: number;
  warnings: Warning[];
}
/**
 * A warning in `fin`'s one warning shape `{code, message, details}` (#571), e.g.
 * `REGISTRY_STALE {days, maxStaleDays, role}`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Warning".
 */
export interface Warning {
  code: string;
  details: {
    [k: string]: unknown;
  };
  message: string;
}
/**
 * `registry.list`'s answer.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RegistryList".
 */
export interface RegistryList {
  problems: RegistryProblem[];
  registries: RegistryStatus[];
}
/**
 * A registry that could not be opened (its config or trusted set is damaged); the others
 * are still listed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RegistryProblem".
 */
export interface RegistryProblem {
  code: string;
  id: string;
  message: string;
}
/**
 * One added registry (spec §5.1: `registry.json` and the trusted set).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RegistryStatus".
 */
export interface RegistryStatus {
  /**
   * Advisories in scope of the trusted set.
   */
  advisoriesTotal: number;
  /**
   * `trust.freshness`: `relaxed` for local folders unless set to `strict`.
   */
  freshness: string;
  id: string;
  /**
   * `local`: a folder (a git registry is a folder the user pulls).
   */
  kind: string;
  /**
   * Milliseconds since the epoch of the last successful refresh, `None` before the first
   * (`state.json` keeps seconds; converted here, the output conventions, #571).
   */
  lastRefreshAt?: number;
  /**
   * `maxStaleDays` from the signed root (default 7, at most 90).
   */
  maxStaleDays: number;
  path: string;
  /**
   * Plugins listed (with at least one version), yanked-only ones included.
   */
  pluginsTotal: number;
  /**
   * The root this registry is trusted through (also the name of its trust directory).
   */
  rootSha256: string;
  /**
   * Whole days past the trusted metadata's earliest expiry, `None` while fresh.
   */
  staleDays?: number;
  trusted: TrustedVersions;
}
/**
 * The versions of the trusted metadata roles; a role not yet fetched has none.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TrustedVersions".
 */
export interface TrustedVersions {
  rootVersion: number;
  snapshotVersion?: number;
  targetsVersion?: number;
  timestampVersion?: number;
}
/**
 * `in/manifest.json` (spec §4.2): built by `fin-node` from the snapshot's asset table,
 * never by the worker.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderManifest".
 */
export interface RenderManifest {
  /**
   * Every asset the snapshot references, once.
   */
  assets: ManifestAsset[];
  fonts?: ManifestFonts1;
  /**
   * The `pcm48` entries the media cache holds for the assets, by asset id (plan 6C Task 21:
   * `media.listen` mixes from them and decodes the originals of the others), pinned for the
   * job's life by the host. Absent for every other kind.
   */
  pcm?: {
    [k: string]: ManifestPcm;
  };
  /**
   * [`MANIFEST_VERSION`].
   */
  version: number;
}
/**
 * Font bytes for captions (plan 6A Decision 3): the server's font cache, read-only, then the
 * project's font asset files by SHA-256.
 */
export interface ManifestFonts1 {
  /**
   * `<server-data>/fonts` (`fonts`).
   */
  cacheInput?: InputName;
  files?: FontFileRef[];
}
/**
 * `media.render` v1: render `[from, to)` of `timeline` at `rev` with `template`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderParams".
 */
export interface RenderParams {
  /**
   * The audio plan's hash over the range (`audio_plan_hash`), filled as `plan_samples` is.
   */
  audioPlan?: string;
  /**
   * The branch of the snapshot (an id, a name or `<name>#<id>`).
   */
  branch: string;
  /**
   * The destination's confinement (`project` for an agent's or an MCP principal's export);
   * read by `finisherd` only, at preflight and at the commit.
   */
  confine?: ExportConfine;
  /**
   * BLAKE3 (lowercase hex) of the preflight facts' canonical JSON; `prepare` recomputes the
   * facts at `rev` and refuses when they moved.
   */
  factsDigest: string;
  from: Rational;
  /**
   * Where `finisherd` commits the file (`--out`, Decision 17): absolute, or relative to the
   * project folder; absent: `workspace/shared/exports/<timeline>-<template>.mp4` (QA renders:
   * `workspace/shared/qa/`). Never read by the worker, which writes `out/` only.
   */
  out?: string;
  /**
   * The file the worker writes in `out/` (`export.mp4`).
   */
  outName: string;
  /**
   * Replace an existing file at the destination (Owner question 9); without it the commit
   * refuses one atomically (`EXPORT_DESTINATION {reason: exists}`).
   */
  overwrite?: boolean;
  /**
   * The content pack `template` came from; absent for a first-party template.
   */
  pack?: TemplatePack;
  /**
   * The plan samples of Decision 8. A submitter leaves them out: the kind's `prepare`
   * computes them from the snapshot it writes and hands them to the worker as
   * `start.job.extra.planSamples` (and in `in/params.json` for `--replay`).
   */
  planSamples?: PlanSample[];
  projectId: string;
  purpose: RenderPurpose;
  /**
   * The hardware video encoders the export chooser took as qualified on this machine (6E
   * Task 31, OD4), each with its check; filled as `plan_samples` is (`start.job.extra.qualified`).
   * The worker opens no other hardware encoder (`render_encode::qualified_only_in`).
   */
  qualified?: QualifiedEncoder[];
  /**
   * The timeline's rate at `rev` (the preflight facts' `range.rate`), when the submitter names
   * it: the commit hook's bound counts the range's frames at it (`preflight::commit_bound`),
   * so it holds below 1 fps; `prepare` refuses one that is not the timeline's, and params
   * without one when the timeline runs below 1 fps (`JOB_PARAMS_INVALID {field: rate}`).
   */
  rate?: Rational;
  /**
   * The timeline's resolution at `rev` (the preflight facts' `resolution`), when the submitter
   * names it: `finisherd` sizes the job's memory by the frame a `size: timeline` template
   * renders; `prepare` refuses one that is not the timeline's (`JOB_PARAMS_INVALID`).
   */
  resolution?: Size;
  /**
   * The rev preflight checked; the kind's `prepare` snapshots the branch at it (Decision 9).
   */
  rev: number;
  /**
   * The video encoders the export chooser took as software (6E Task 31): the probe row's `hw`
   * was false (VideoToolbox gives a software session on a VM), so the worker opens them
   * without a check; filled as `qualified` is (`start.job.extra.software`). Absent (an older
   * host): the worker goes by each backend's own `hw()`.
   */
  software?: string[];
  /**
   * The resolved template, copied in.
   */
  template: FormatTemplate;
  timeline: string;
  to: Rational;
}
/**
 * What `media.render` v1 answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RenderResult".
 */
export interface RenderResult {
  /**
   * `job.done`'s `media` object (6E Task 16), only with `start.diagnostics` on: `finisherd`
   * keeps it through the commit for the journal. No path, no file name.
   */
  media?: JobMedia;
  report: ExportReport;
}
/**
 * The resolved active layout for a client or project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ResolvedLayout".
 */
export interface ResolvedLayout {
  /**
   * Active dock assignments, with absent surfaces removed when `available_surfaces` was given.
   */
  docks: DockAssignment[];
  /**
   * Present when the default layout was used instead of a named layout.
   */
  fallback?: LayoutFallbackReason;
  /**
   * The `ui.layout` ref requested (retained when falling back so callers can report it).
   */
  requested?: string;
  /**
   * Selected layout id, or `None` when falling back to [`default_layout`].
   */
  selected?: string;
  /**
   * Surfaces named by the selected layout that were absent from `available_surfaces` and skipped
   * (fc §5.7).
   */
  skippedSurfaces: string[];
}
/**
 * The resolved active theme for a client or project.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ResolvedTheme".
 */
export interface ResolvedTheme {
  base: ThemeBase;
  /**
   * Present when the built-in base theme was used instead of a named theme.
   */
  fallback?: ThemeFallbackReason;
  /**
   * The `ui.theme` ref requested (retained when falling back so callers can report it).
   */
  requested?: string;
  /**
   * Selected theme id, or `None` when falling back to the built-in base theme.
   */
  selected?: string;
  /**
   * Complete token map (missing tokens filled from `base`; never includes locked tokens).
   */
  tokens: {
    [k: string]: TokenValue;
  };
}
/**
 * One entry of a review plan: a source record (`tx_id` on `branch` at `seq`) and its origin
 * root (`origin`, what decisions and `include` name), its kind, record author, number of
 * intent ops and commit time (unix ms), and what the merge does with it. `reason`: the
 * conflict or exclusion reason (absent for `willMerge` and `alreadyPresent`); `blame`: the
 * record a conflict is blamed on, when there is one. `actor`: the agent actor the server
 * knows for the record (sub-project 7A's tracker), never set by the planner. `stack`: the
 * undo stack an `undo` or `redo` record acts on ([`StackKey::of_record`]), only when it is not
 * its author's own (a rollback by a person or a parent session, arch D44, #309): review scope
 * follows it, so such a record stays with the session whose stack it is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReviewEntry".
 */
export interface ReviewEntry {
  /**
   * The journal's [`Actor`](crate::events::Actor) shape (#571: typed on the wire; kept a
   * `Value` here, as the server fills it).
   */
  actor?: Actor;
  author: string;
  blame?: string;
  branch: string;
  /**
   * Milliseconds since the Unix epoch (`fin`'s output conventions, #571).
   */
  committedAt: number;
  kind: RecordKind;
  opsCount: number;
  origin: string;
  reason?: string;
  seq: number;
  stack?: string;
  status: EntryStatus;
  txId: string;
}
/**
 * A branch head as a review plan saw it: the branch id, its head seq and the `txHash` of the
 * record there (absent at a root's start), so a rewind to the same seq is told apart (plan 5E
 * Decision 9); `generation`: the branch's generation, read in the plan's own transaction, so
 * a merge or drop of what the plan listed can pin it (`MergeReq`/`DropReq`
 * `sourceGeneration`, #355). Always set by `review_plan`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReviewHead".
 */
export interface ReviewHead {
  branch: string;
  /**
   * `branchGeneration` on the wire (#571: `generation` is a policy generation, a number).
   */
  branchGeneration?: Generation;
  hash?: string;
  seq: number;
}
/**
 * [`Store::review_plan`](crate::Store::review_plan)'s answer (plan 5E Decision 7): what a
 * merge of `source` into `target` would do at these heads, one entry per candidate and per
 * source record the target already holds, oldest first; `conflicts`: the candidates that
 * conflict (as a `skipConflicting` merge would skip them). At most
 * [`REVIEW_PLAN_MAX`](crate::REVIEW_PLAN_MAX) entries and conflicts, the oldest:
 * `truncated` when there were more.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ReviewPlan".
 */
export interface ReviewPlan {
  conflicts: Conflict[];
  entries: ReviewEntry[];
  /**
   * `sourceHead` and `targetHead` on the wire (#571: `source` and `target` name branches).
   */
  sourceHead: ReviewHead;
  targetHead: ReviewHead;
  truncated: boolean;
}
/**
 * A role definition as its file writes it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RoleDefinition".
 */
export interface RoleDefinition {
  budget: RoleBudget;
  /**
   * Declares the critic (8J Task 5): only ever `true`.
   */
  critic?: true;
  defaultMode: AgentMode;
  modeCeiling: AgentMode;
  models: RoleModels;
  /**
   * The local name (`<pack>:<name>` is its qualified id).
   */
  name: string;
  prompt: RolePrompt;
  rules: RoleRule[];
  spawn?: RoleSpawn;
  title: string;
  tools: RoleTools;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RolePrompt".
 */
export interface RolePrompt {
  /**
   * `fin guide` topics.
   */
  skills: string[];
  text: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RoleRule".
 */
export interface RoleRule {
  /**
   * A command glob (`render`, `asset.*`, `plugin:@acme/*`, `tool:Bash(curl *)`).
   */
  command: string;
  effect: RuleEffect;
  id: string;
  where?: RuleWhere;
}
/**
 * The conditions a rule applies under; all that are present must hold.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RuleWhere".
 */
export interface RuleWhere {
  branch?: string;
  bytesOver?: number;
  /**
   * Never in a role (`notSupported`, #185: no per-call cost estimate yet); kept in the type
   * because the other layers read it.
   */
  costOver?: number;
  minutesOver?: number;
  mode?: AgentMode;
  /**
   * At least one, each once (checked).
   */
  pluginHolds?: PluginHold[];
  preset?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "RoleTools".
 */
export interface RoleTools {
  /**
   * Names of [`ROLE_TOOLS`], at least one (checked).
   */
  allow: string[];
}
/**
 * What `fin-sandbox-exec --probe` prints.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxLauncherProbe".
 */
export interface SandboxLauncherProbe {
  namespaces: SandboxNamespaces;
}
/**
 * Every profile's status on this host (`sandboxStatus()` in fin-node).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SandboxStatus".
 */
export interface SandboxStatus {
  agent: SandboxMechanism;
  hook: SandboxMechanism;
  /**
   * Windows: whether the no-network WFP filter is there (#441).
   */
  network: SandboxNetworkFilter;
  os: SandboxOs;
  plugin: SandboxMechanism;
  worker: SandboxMechanism;
}
/**
 * A saved prompt: a role and a mode, and a template whose `{{name}}` slots are typed parameters.
 * A person starts one by its name, or a pack's by its qualified id; an agent never does.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SavedPrompt".
 */
export interface SavedPrompt {
  budget?: PromptBudget;
  mode: AgentMode;
  name: string;
  /**
   * At most [`PROMPT_PARAMS_MAX`] (checked, not in the schema: an array bound would type it
   * as tuples).
   */
  params: SavedPromptParam[];
  /**
   * The role's local name.
   */
  role: string;
  template: string;
  title: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SavedPromptParam".
 */
export interface SavedPromptParam {
  default?: PromptDefault;
  max?: number;
  min?: number;
  name: string;
  type: SavedPromptParamType;
  values?: string[];
}
/**
 * One batch file of a scan (Decision 26): up to 4,096 entries, in `seq` order per job.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ScanBatch".
 */
export interface ScanBatch {
  dirsDone: DirDone[];
  entries: ScanEntry[];
  seq: number;
}
/**
 * One entry of a directory listing, as a scan reports it (Decision 25 keys rows by
 * `(dir, name)` on raw bytes).
 *
 * - `name`: the raw component the entry is opened by; for a Nextcloud, ownCloud or iCloud
 *   stub it is the name the stub **stands for** (`placeholder` says which stub), so the row
 *   survives hydration; a stub whose real file is also listed is `excluded` with
 *   `STUB_SHADOWED` under its own name.
 * - `name_nfc`, `name_lossy`: the NFC display name ([`crate::names`]); `rel_key`: the
 *   lookup key, `/`-joined and case-folded on case-insensitive roots. Neither is unique.
 * - `dev`, `file_id`: rename hints only (`dev:fileId`, Decision 22); `None` where the OS or
 *   server gives none.
 * - `mount_root`: the entry is the root of a nested mount; `automount`: an automount point,
 *   never descended (`excluded: AUTOMOUNT`).
 * - `excluded`: the exclusion code ([`crate::exclude::code`]) or `None`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ScanEntry".
 */
export interface ScanEntry {
  automount: boolean;
  dev?: string;
  dir: RawRel;
  entryType: EntryType;
  excluded?: string;
  fileId?: string;
  mountRoot: boolean;
  mtimeNs: string;
  name: string;
  nameLossy: boolean;
  nameNfc: string;
  placeholder?: Placeholder;
  relKey: string;
  reparseTag?: number;
  size: number;
}
/**
 * Why a schema is outside the subset: `at` is a JSON pointer into the schema.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SchemaError".
 */
export interface SchemaError {
  at: string;
  message: string;
  /**
   * `keyword`, `type`, `topType`, `additionalProperties`, `properties`, `required`,
   * `items`, `bound`, `enum`, `const`, `pattern`, `description`, `depth` or `budget`.
   */
  problem: string;
}
/**
 * A requested self-sandbox: a profile name and its arguments.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SelfSandbox".
 */
export interface SelfSandbox {
  args?: unknown;
  profile: string;
}
/**
 * What changed in the session's state since a client store last took its changes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionChanges".
 */
export interface SessionChanges {
  /**
   * Read everything; the other fields are empty.
   */
  all: boolean;
  /**
   * The entities to read again; one that is not read back is gone.
   */
  changed: SessionIds;
  /**
   * The project's own part changed.
   */
  project: boolean;
  /**
   * The shifts of every other item, in order.
   */
  shifts: SessionShift[];
}
/**
 * Entity ids by kind: the entities a take of the session's changes names, and the ones to read.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionIds".
 */
export interface SessionIds {
  asset: string[];
  bin: string[];
  item: string[];
  style: string[];
  timeline: string[];
  track: string[];
}
/**
 * Every item on `track` starting at or after `from` moved by `by`, unless the take names it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionShift".
 */
export interface SessionShift {
  by: Rational;
  from: Rational;
  track: string;
}
/**
 * The project's own part and entities of it, by kind (asset, bin, style, timeline, track, item)
 * and then by id.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionEntities".
 */
export interface SessionEntities {
  entities: Upsert[];
  project: PatchProject;
}
/**
 * The ids [`Session::entities_by_ids`] is asked for, by kind: a kind left out names none, so
 * what a take gives in `changed` ([`Ids`]) is one as it is.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SessionIdsToRead".
 */
export interface SessionIdsToRead {
  asset?: string[];
  bin?: string[];
  item?: string[];
  style?: string[];
  timeline?: string[];
  track?: string[];
}
/**
 * A record kept in quarantine ([`TxStatus::SetAside`](crate::TxStatus)). `reason`:
 * `SUPERSEDED`, `DIVERGED_TAIL`, `SALVAGED`, `MISSING_FROM_FOLDER`, `STALE_EPOCH`,
 * `MALFORMED`, `CONFLICT_COPY`, `ID_COLLISION`, `IMPORTED`; `origin`: `local`, `folder`,
 * `foreign`, `salvage`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SetAside".
 */
export interface SetAside {
  branch: string;
  origin: string;
  reason: string;
  txId: string;
}
/**
 * One of a plugin's own settings (§3.12), `@publisher/name:<key>`; a plugin reads only its own
 * keys, in `PluginContext.settings` (8I Task 12).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SettingContribution".
 */
export interface SettingContribution {
  /**
   * Whether a non-human caller of `customise.get` sees it; not by default.
   */
  agentVisible?: boolean;
  /**
   * The plugin's default, of `type` and within the bounds.
   */
  default: unknown;
  /**
   * A message key in the `en` catalogue.
   */
  description: string;
  /**
   * `[a-z][A-Za-z0-9]*` segments joined by `.`, at most 64 bytes, unique in the plugin.
   */
  key: string;
  /**
   * The greatest value of an `int` or `number`.
   */
  max?: number;
  /**
   * A `string`'s most characters, 1 to 1024 (8I Decision 6).
   */
  maxLength?: number;
  /**
   * The least value of an `int` or `number`.
   */
  min?: number;
  /**
   * The layers that may set it, each once, at least one.
   */
  scope: SettingScope[];
  /**
   * A message key in the `en` catalogue.
   */
  title: string;
  type: SettingType;
  /**
   * An `enum`'s values, each once.
   */
  values?: string[];
}
/**
 * `media.shaderCache` v1 takes no params, by design: what it writes is native code every
 * confined media worker loads, so nothing a client says may shape it (it is only ever
 * submitted by `finisherd`, as the `system` owner).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ShaderCacheParams".
 */
export interface ShaderCacheParams {}
/**
 * What the warm-up drew on: the pipelines it built, the adapter (with its driver's identity)
 * and the worker's build. `finisherd` keys the published cache on the adapter, the driver and
 * the build, and warms again only when one of them changes.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ShaderCacheResult".
 */
export interface ShaderCacheResult {
  adapter: GpuAdapter;
  /**
   * A Mesa driver: it keeps a Fossilize cache, so an empty `out/` is a failure to keep the
   * current cache over, not a driver without one.
   */
  mesa: boolean;
  pipelines: number;
  /**
   * [`RENDER_VERSION`](crate::RENDER_VERSION).
   */
  renderVersion: number;
  /**
   * The compositor's pipeline set (`fin_compositor::shader_digest`), as `media.capabilities`
   * reports it in `worker.shaderDigest`.
   */
  shaderDigest: string;
  /**
   * The `fin-workers` crate's version.
   */
  workerVersion: string;
}
/**
 * A pack's skill, a `fin guide` topic its roles and `fin guide` name by `@publisher/pack:slug`:
 * a Markdown file whose front matter holds exactly `slug`, `title`, `summary` and `version`, the
 * whole file at most 1,200 tokens. Agent-facing content: medium risk, never auto-updated.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Skill".
 */
export interface Skill {
  /**
   * The local name, a lower-case slug; the file is named `<slug>.md`.
   */
  slug: string;
  /**
   * One line, at most 120 characters: what `fin guide` lists and a role's prompt names.
   */
  summary: string;
  /**
   * The Markdown after the front matter, trimmed.
   */
  text: string;
  /**
   * The topic's title.
   */
  title: string;
  /**
   * The topic's revision, a positive integer.
   */
  version: number;
}
/**
 * A stack's undo and redo stacks on a branch, bottom first (the top is the last entry).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Stacks".
 */
export interface Stacks {
  redo: UnitEntry[];
  undo: UnitEntry[];
}
/**
 * One entry of an undo or redo stack.
 *
 * - `id`: what an `undo` names in `undoes` (a record's txId, a merge group's `mergeId`, the
 *   redo record's txId for a redo unit), or, on the redo stack, the undo record's txId;
 * - `records`: the txIds of its records, oldest first: whose stored `inverse` an undo (or,
 *   for an undo record, a redo) takes;
 * - `last_seq`: the seq of its last record, the frame its inverses apply in.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UnitEntry".
 */
export interface UnitEntry {
  id: string;
  lastSeq: number;
  records: string[];
  /**
   * The record whose stored `inverse` an undo uses: the unit's records, or the redo
   * record that recreated it (Decision 23).
   */
  source: UnitSource;
}
/**
 * `strip.json`: where each time of the source is in the sprites.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StripIndex".
 */
export interface StripIndex {
  /**
   * [`STRIP_SPRITE_SECONDS`].
   */
  spriteSeconds: number;
  sprites: StripSprite[];
  tileHeight: number;
  /**
   * [`STRIP_TILE_SECONDS`].
   */
  tileSeconds: number;
  tileWidth: number;
  version: number;
}
/**
 * One sprite of `strip.json`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StripSprite".
 */
export interface StripSprite {
  file: string;
  tiles: StripTile[];
}
/**
 * One tile of a sprite in `strip.json`: its source time and the original frame it shows; its
 * x offset in the sprite is its position times the tile width.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "StripTile".
 */
export interface StripTile {
  at: Rational;
  frame: number;
}
/**
 * Values and aliases a pack proposes for a person's `user` layer (§3.5, §4.5): listed in the
 * install plan and written only for the entries the person ticks.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SuggestionContribution".
 */
export interface SuggestionContribution {
  names?: {
    [k: string]: {
      [k: string]: string;
    };
  };
  /**
   * A message key in the `en` catalogue.
   */
  title: string;
  values?: {
    [k: string]: unknown;
  };
}
/**
 * `media.svgCheck` v2: check the SVG in `in/svg.svg`, whose BLAKE3 is `blake3` (the identity
 * the host keeps the verdict and dedupes the job under, 6D Decision 29; v1 had none; the worker
 * refuses other bytes and answers it again) and whose probe fingerprint is `fingerprint`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SvgCheckParams".
 */
export interface SvgCheckParams {
  /**
   * The BLAKE3 (hex) of the whole input, as the host staged it.
   */
  blake3: string;
  /**
   * The faces the text is converted with, each font file in [`svg_check_font`] (the job's
   * grant): the check refuses (`JOB_INPUT_INVALID`) a file missing or not of its SHA-256,
   * never converting with fewer. None: text lays out nothing. Part of the verdict's key.
   */
  faces?: SvgFace[];
  fingerprint: string;
}
/**
 * A face an SVG's text is converted with: a pinned font file, by its SHA-256 (64 lowercase hex
 * digits), and the face's index in it. Lists of faces are sorted and without duplicates.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SvgFace".
 */
export interface SvgFace {
  face: number;
  sha256: string;
}
/**
 * What a passing check answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SvgCheckResult".
 */
export interface SvgCheckResult {
  /**
   * BLAKE3 of the bytes checked (hex): a look draws only these bytes.
   */
  blake3: string;
  /**
   * The faces the text was converted with (the params', sorted): what a look's listing of
   * this pass names ([`SvgChecked::faces`]).
   */
  faces?: SvgFace[];
  fingerprint: string;
  /**
   * The font families usvg asked for (`svgFonts`), sorted.
   */
  fonts: string[];
  /**
   * Wall time of the check inside the worker (read, pre-pass, conversion, raster).
   */
  millis: number;
  /**
   * The worker's own resident high-water mark when it answered (`getrusage`'s `ru_maxrss`:
   * every peak, also one the job host's 1 s sampler misses); none on Windows. Where memory is
   * only sampled (macOS), finisherd keeps a pass only when this is at most half the sampler's
   * limit (second review of 455bb558, B; `apps/finisherd/src/media/svg-check.ts`).
   */
  peakRssBytes?: number;
  /**
   * The raster drawn: the largest any look can ask for (`fin_graphics::svg::largest_raster`).
   */
  raster: Size;
  /**
   * The root's size in px.
   */
  size: Size;
}
/**
 * One passing check, as the look needs it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SvgChecked".
 */
export interface SvgChecked {
  blake3: string;
  /**
   * The faces the check converted with ([`SvgCheckResult::faces`]): the look converts with
   * those of them the project pins, never another (a pinned family whose faces are not here
   * draws nothing, a part skip `LAYER_UNAVAILABLE {reason: svgUnchecked, why: otherFaces}`, or
   * `facesRefused` / `faceMissing`, not retryable: `fin-workers`' `media/svgs.rs`).
   */
  faces?: SvgFace[];
  /**
   * The faces whose check of these bytes was refused and kept (`SVG_UNSAFE`, `SVG_INVALID`):
   * a pinned family of one of them draws nothing, a part skip `LAYER_UNAVAILABLE {reason:
   * svgUnchecked, why: facesRefused}` that a retry meets again (no check of them starts).
   */
  facesRefused?: SvgFacesRefused;
  fingerprint: string;
  /**
   * The raster the check drew: a look's raster is at most this on each axis.
   */
  raster: Size;
}
/**
 * A kept refusal of a faced check ([`SvgChecked::faces_refused`]): the faces it named, and the
 * refusal's code and `details.reason`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SvgFacesRefused".
 */
export interface SvgFacesRefused {
  /**
   * `SVG_UNSAFE` or `SVG_INVALID`.
   */
  code: string;
  faces: SvgFace[];
  reason?: string;
}
/**
 * `in/svg-checks.json` of a `media.look`: the passing checks of the manifest's SVG assets.
 * An SVG asset whose fingerprint is not listed (or whose bytes' BLAKE3 differs) is skipped
 * `LAYER_UNAVAILABLE {reason: svgUnchecked}`. A missing file lists nothing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "SvgChecks".
 */
export interface SvgChecks {
  checks: SvgChecked[];
  version: number;
}
/**
 * A package target's signed custom metadata (`custom` in its publisher's delegated role): one
 * type for the editor that signs it, the TUF client that reads it and the plan that checks it.
 * The reader is tolerant (#652): a key this host does not know is ignored unless `critical`
 * lists it, and a `kind` or platform it does not know is kept by its spelling.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TargetCustom".
 */
export interface TargetCustom {
  bytesUnpacked: number;
  /**
   * The keys a host must understand to use this version (#652; JWS `crit`): a listed key
   * this host does not know, present in the map, marks the version `needsNewerHost` and
   * install refuses it `PLUGIN_HOST_TOO_OLD`. Never lists a `BASELINE_KEYS` key. Anything
   * but a list of strings is not valid metadata.
   */
  critical?: string[];
  hostApi: string;
  id: string;
  /**
   * An unknown kind reads as needing a newer host ([`TargetCustom::needs_newer_host`]).
   */
  kind: PluginKind | string;
  license: string;
  /**
   * Lowercase hex SHA-256 of `finisher-plugin.json`.
   */
  manifestSha256: string;
  /**
   * A node plugin's Node range (the manifest's `runtime.node`) as `VersionReq` prints it, as
   * `hostApi` is; absent for any other runtime (#535). Search marks from it a range this
   * host's Node misses; the plan checks it against the manifest. Present means a string: a
   * signed `null` does not parse.
   */
  node?: string;
  /**
   * [`permissions_digest`] of the manifest's permissions.
   */
  permissionsDigest: string;
  /**
   * An unknown platform matches no host and needs a newer host.
   */
  platforms?: (Platform | string)[];
  /**
   * The manifest's `requires` (host-API feature ids, arch D39), sorted and once each;
   * absent for a legacy manifest, present even when empty (#428). Search says from it what
   * this host lacks; the plan checks it against the manifest. Present means a list: a signed
   * `null` does not parse.
   */
  requires?: FeatureId[];
  version: string;
  yanked?: boolean;
}
/**
 * `media.templateCheck` v2: check the dotLottie in `in/template.lottie`, whose BLAKE3 is
 * `blake3` (the identity the host keeps the verdict and dedupes the job under; v1 had none) and
 * whose probe fingerprint is `fingerprint` (for errors). `asset`: the asset id the commit gate
 * checks it for (absent for `asset.probe`: no id yet), for its errors.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateCheckParams".
 */
export interface TemplateCheckParams {
  asset?: string;
  /**
   * The BLAKE3 (hex) of the whole input, as the host staged it: the worker refuses other bytes.
   */
  blake3: string;
  fingerprint: string;
}
/**
 * What a passing check answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateCheckResult".
 */
export interface TemplateCheckResult {
  /**
   * BLAKE3 of the bytes checked (hex): the params' (the worker refuses other bytes), answered so
   * the host keeps a pass only under the key it names.
   */
  blake3: string;
  /**
   * The frames drawn ([`TEMPLATE_CHECK_FRAMES`]).
   */
  frames: number;
  /**
   * Wall time of the check inside the worker (read, load, frames).
   */
  millis: number;
  /**
   * The worker's own resident high-water mark when it answered (`ru_maxrss`), as
   * `media.svgCheck`'s: where memory is only sampled (macOS), finisherd keeps a pass only when
   * this is at most half the sampler's limit. None on Windows.
   */
  peakRssBytes?: number;
}
/**
 * One passing template check, as the look needs it: the BLAKE3 a check last passed for the
 * fingerprint, and the size classes its bytes' kept verdicts cover (#238).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateChecked".
 */
export interface TemplateChecked {
  blake3: string;
  fingerprint: string;
  /**
   * The smallest class with a kept refusal, if any.
   */
  refused?: TemplateSizeRefusal;
  /**
   * The largest class with a kept pass ([`TEMPLATE_CHECK_SIDE`]: only the base check's; a file
   * written before #238 lists none other).
   */
  side?: number;
}
/**
 * A kept refusal of a sized check: its class and its `TEMPLATE_INVALID` reason.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateSizeRefusal".
 */
export interface TemplateSizeRefusal {
  reason: string;
  side: number;
}
/**
 * `in/template-checks.json` of a `media.look`: the passing checks of the manifest's template
 * assets. A template asset whose fingerprint is not listed (or whose bytes' BLAKE3 differs) is
 * skipped `TEMPLATE_UNCHECKED {reason: noVerdict|otherBytes}` (only `noVerdict` retryable), never
 * loaded. A raster above the classes a listed check covers (#238) is drawn once the host's
 * check of its class passes (asked and waited for within the look's budget); else it is skipped
 * `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}` (retryable), or past a kept refusal
 * `TEMPLATE_INVALID {reason, side}`. A missing file lists nothing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateChecks".
 */
export interface TemplateChecks {
  checks: TemplateChecked[];
  version: number;
}
/**
 * The class one template is checked at for an export: above the base check's side only.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateSide".
 */
export interface TemplateSide {
  asset: string;
  /**
   * Its items in the range, in id order.
   */
  items: string[];
  /**
   * The size class ([`template_size_class`]).
   */
  side: number;
}
/**
 * `media.templateSizeCheck` v1 (#238): the base check's input, drawn at the class `side` (one
 * of [`TEMPLATE_SIZE_CLASSES`]) at [`template_class_raster`].
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateSizeCheckParams".
 */
export interface TemplateSizeCheckParams {
  asset?: string;
  blake3: string;
  fingerprint: string;
  side: number;
}
/**
 * What a passing sized check answers ([`TemplateCheckResult`]'s fields and its class).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TemplateSizeCheckResult".
 */
export interface TemplateSizeCheckResult {
  blake3: string;
  frames: number;
  millis: number;
  peakRssBytes?: number;
  side: number;
}
/**
 * `test.badHello` (family `testbad`): its `hello` claims another envelope.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestBadHelloParams".
 */
export interface TestBadHelloParams {}
/**
 * `test.call`: one host call; returns the reply.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCallParams".
 */
export interface TestCallParams {
  method: string;
  params?: unknown;
}
/**
 * `test.checkpoint` (resumable): a checkpoint per step; crashes on attempt 1 at
 * `crashAt`; holds at `holdAt`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCheckpointParams".
 */
export interface TestCheckpointParams {
  crashAt?: number;
  /**
   * A run that resumes no checkpoint holds before this step until it is cancelled or
   * paused (a pause that always finds the job running, however slow the machine).
   */
  holdAt?: number;
  stepMs?: number;
  steps: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCheckpointResult".
 */
export interface TestCheckpointResult {
  resumedFrom: number;
  steps: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCountResult".
 */
export interface TestCountResult {
  sent: number;
}
/**
 * `test.crash` (batch): `begin`/`item` per item; crashes inside a poison item (before
 * its `begin` with `between`), or inside the second item of any run of two or more with
 * `crashOnSecond`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCrashParams".
 */
export interface TestCrashParams {
  between?: boolean;
  crashOnSecond?: boolean;
  how: TestCrashHow;
  /**
   * Milliseconds per item.
   */
  itemMs?: number;
  items: string[];
  poison?: string[];
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestCrashResult".
 */
export interface TestCrashResult {
  done: string[];
}
/**
 * `test.diag`: one `diag` of kind `test.diag`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestDiagParams".
 */
export interface TestDiagParams {}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestDiagResult".
 */
export interface TestDiagResult {
  sent: boolean;
}
/**
 * `test.echo`: returns `value`, plus what `report` asks about the process.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestEchoParams".
 */
export interface TestEchoParams {
  report?: TestEchoReport[];
  value: unknown;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestEchoResult".
 */
export interface TestEchoResult {
  args?: string[];
  cgroup?: string;
  cwd?: string;
  env?: {
    [k: string]: string;
  };
  fds?: number[];
  nice?: number;
  pdeathsig?: number;
  pid: number;
  value: unknown;
}
/**
 * `test.exitAfterResult`: writes `result` and exits 0 at once.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestExitAfterResultParams".
 */
export interface TestExitAfterResultParams {}
/**
 * `test.fail`: answers `error {code, retry}` on every attempt up to `failUntil` (every
 * attempt without it), then succeeds with the attempt number.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestFailParams".
 */
export interface TestFailParams {
  code: string;
  failUntil?: number;
  /**
   * How the engine may retry after a worker `error` (Decision 31).
   */
  retry?: "never" | "backoff" | "fresh";
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestFailResult".
 */
export interface TestFailResult {
  attempt: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestFileReport".
 */
export interface TestFileReport {
  bytes: number;
  /**
   * FNV-1a 64 of the content after the run, as hex.
   */
  hash: string;
  mode: FileMode;
  name: string;
}
/**
 * `test.files`: writes a pattern into every `write` file, reads every `read` file, and
 * leaves a file in each `write` directory; fails (`retry: backoff`) on attempt
 * `failOnAttempt`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestFilesParams".
 */
export interface TestFilesParams {
  failOnAttempt?: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestFilesResult".
 */
export interface TestFilesResult {
  files: TestFileReport[];
  outEmpty?: boolean;
}
/**
 * `test.garbage`: commits the protocol violation `what`, then waits to be killed.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestGarbageParams".
 */
export interface TestGarbageParams {
  what: TestGarbage;
}
/**
 * `test.hang`: stops `alive`, stops reading stdin (EOF unseen, the pipe fills) and blocks.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestHangParams".
 */
export interface TestHangParams {}
/**
 * `test.helper`: the job of a test helper (`helper` picks its behaviour).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestHelperParams".
 */
export interface TestHelperParams {
  delayMs?: number;
  /**
   * The test helper's behaviour (`fin-workers --helper test:<behaviour>`).
   */
  helper?: "ok" | "exitEarly" | "hang" | "spawn" | "call";
  /**
   * After `delayMs`, waits (checking cancel) until this plain filename exists as a regular file in the job's `tmp/`.
   */
  releaseFile?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestHelperResult".
 */
export interface TestHelperResult {
  helpers: string[];
}
/**
 * `media.testMatteProducer` v1 (test-hooks builds only): a moving circle's alpha as chunks in
 * the job's `out/`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestMatteProducerParams".
 */
export interface TestMatteProducerParams {
  frames: number;
  height: number;
  width: number;
}
/**
 * What the test producer answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestMatteProducerResult".
 */
export interface TestMatteProducerResult {
  chunks: number;
  frames: number;
  height: number;
  width: number;
}
/**
 * `test.oom`: allocates and touches `mib` MiB, maps `mapFile` (if given) read-only and
 * reads every page of it, writes `1` to `readyFile` (if given), then holds.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestOomParams".
 */
export interface TestOomParams {
  /**
   * Hold the memory this long before answering.
   */
  holdMs?: number;
  /**
   * A file (mapped name, or under the job directory) to map: file-backed pages.
   */
  mapFile?: string;
  mib: number;
  /**
   * A file to write once the memory is held.
   */
  readyFile?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestOomResult".
 */
export interface TestOomResult {
  mib: number;
}
/**
 * `test.pluginMinor` (family `testplugin`): `hello` with minor 1 and no envelope, then a
 * message of an unknown type with an `id`. `key` is its warm key.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestPluginMinorParams".
 */
export interface TestPluginMinorParams {
  key?: string;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestPluginMinorResult".
 */
export interface TestPluginMinorResult {
  key?: string;
  pid: number;
  reply: unknown;
  served: number;
}
/**
 * `test.progressFlood`: `n` progress messages as fast as it can; with `stderrBytes`, `n`
 * stderr lines of that many bytes (`flood <i> ` then padding) instead.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestProgressFloodParams".
 */
export interface TestProgressFloodParams {
  n: number;
  stderrBytes?: number;
}
/**
 * `test.qos`: reports its QoS class at the start (`before`) and sends a progress of 0.
 * Without `releaseFile`, waits (checking cancel) until a `promote` raised it to utility or
 * `waitMs` passed (default 120 s). With `releaseFile` (a plain filename under the job's
 * `tmp/`), samples its class, sends a progress of 0 in phase `waiting_release` and waits
 * (checking cancel) until that regular file exists, sending a progress of 1 once a `promote`
 * raised it to utility by the time the file is seen (`class` is that last sample).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestQosParams".
 */
export interface TestQosParams {
  /**
   * A job-local plain filename under `tmp/`: the job cannot end before that regular file exists.
   */
  releaseFile?: string;
  waitMs?: number;
}
/**
 * `test.qos`: its class at the start and at the end (`default`, `utility`, `background`),
 * and the encoder-hang deadline a 2 s base gets now (milliseconds).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestQosResult".
 */
export interface TestQosResult {
  before: string;
  class: string;
  encoderHangMs: number;
}
/**
 * `test.sleep`: sleeps `ms` (checking cancel), with optional progress.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestSleepParams".
 */
export interface TestSleepParams {
  ms: number;
  progressEveryMs?: number;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestSleepResult".
 */
export interface TestSleepResult {
  sleptMs: number;
}
/**
 * `test.spawn` (breaks the no-process rule on purpose): double-forks a sleeping
 * grandchild, writes the pids to the mapped file `out`, then sleeps.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestSpawnParams".
 */
export interface TestSpawnParams {
  detach: TestDetach;
  /**
   * How long the grandchild sleeps (default 600 s).
   */
  grandchildMs?: number;
  out: string;
}
/**
 * What `test.spawn` writes to its `out` file (JSON, then zero padding).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestSpawnPids".
 */
export interface TestSpawnPids {
  grandchild: number;
  mid: number;
  worker: number;
}
/**
 * `test.stall`: keeps `alive`, never reports progress, ends at cancel.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestStallParams".
 */
export interface TestStallParams {}
/**
 * `test.warm` (warm): returns `value` with the pid and how many jobs the process served.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestWarmParams".
 */
export interface TestWarmParams {
  delayMs?: number;
  /**
   * A job-directory file kept open past `ready` (breaks the warm contract on purpose).
   */
  holdFile?: string;
  /**
   * Paths the worker tries to read (plan 7C Task 12): each answered with the errno of
   * the attempt, `null` when it read. A path starting with `!` is renamed instead (to
   * `<path>.moved`, and back when it worked): what replacing it with a link would need.
   */
  probe?: string[];
  value: unknown;
}
/**
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TestWarmResult".
 */
export interface TestWarmResult {
  pid: number;
  /**
   * One errno (or `null`) per `probe` path, in order.
   */
  probes?: (number | null)[];
  served: number;
  value: unknown;
}
/**
 * What a thumbnail item reports (`item` value): its file in the entry and what it shows.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbItem".
 */
export interface ThumbItem {
  /**
   * The requested time (thumbnails).
   */
  at?: Rational;
  file: string;
  /**
   * The original frame index shown (`frame_at`), thumbnails only.
   */
  frame?: number;
  height: number;
  /**
   * The tiles of the sprite (filmstrips).
   */
  tiles?: number;
  width: number;
}
/**
 * `media.thumbs` v1: thumbnails or a filmstrip of the asset `asset` (content `fingerprint`),
 * which the cache knows as `key`. A batch kind whose items are the thumbnails or sprites.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbsParams".
 */
export interface ThumbsParams {
  /**
   * A project asset, through the job's `in/manifest.json` (its fingerprint there must be
   * `fingerprint`, else `ASSET_CHANGED`).
   */
  asset: string;
  /**
   * The branch whose head names the asset (`main` when absent). Host only.
   */
  branch?: string;
  /**
   * The vendor class the host expects the original's decoder to have (part of the key).
   */
  decoderClass: VendorClass;
  /**
   * The source's display size, for the kind's memory rule (Decision 18). Host only.
   */
  display?: Size;
  fingerprint: string;
  /**
   * [`thumbs_key`] of the fields above: where the host commits the entry.
   */
  key: string;
  mode: ThumbsMode;
  /**
   * The items still to make (a retry after a crash: the engine restricts the params to the
   * items it has not acknowledged); all of them when absent. Files of the others are kept.
   */
  only?: string[];
  /**
   * The project that asked (host only: `prepare` writes the manifest from its branch head,
   * `onSucceeded` commits the entry for it).
   */
  projectId?: string;
}
/**
 * What `mediaThumbsPlan` answers.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbsPlan".
 */
export interface ThumbsPlan {
  /**
   * The backend the report names first for the original's codec (absent when planned from
   * a proxy's `decoderClass`).
   */
  decoder?: string;
  decoderClass: VendorClass;
  /**
   * The job's items.
   */
  items: string[];
  key: string;
  /**
   * The mode with a filmstrip's sprite count filled in.
   */
  mode: ThumbsMode;
}
/**
 * What `mediaThumbsPlan` (fin-node) is asked: the key of a `media.thumbs` job before it is
 * submitted. The decoder class comes from the original (`sourceCodec` and the report's
 * `decoders` for it: the first that decodes it) or, when the original is not read, from the
 * `1080` proxy entry the worker will read (`decoderClass`, which its `meta.json` records:
 * Decision 11 keys the original's decoder class either way). Exactly one of the two.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbsPlanRequest".
 */
export interface ThumbsPlanRequest {
  /**
   * The original's decoder class as a proxy entry records it (instead of `sourceCodec`).
   */
  decoderClass?: VendorClass;
  /**
   * The report's backends for `source_codec`, in the order they are tried.
   */
  decoders?: string[];
  /**
   * The source's duration in seconds (`MediaInfo.duration`; filmstrips).
   */
  duration?: Rational;
  fingerprint: string;
  /**
   * A filmstrip with `sprites: 0` (or none) is planned from `duration`.
   */
  mode: ThumbsMode;
  /**
   * The original's video codec (the asset's `video.codec`).
   */
  sourceCodec?: VideoCodec;
}
/**
 * What a `media.thumbs` run answers: where its frames came from.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ThumbsRun".
 */
export interface ThumbsRun {
  /**
   * The entry is complete (`meta.json` written).
   */
  complete: boolean;
  /**
   * Items made in this run.
   */
  made: number;
  media?: JobMedia;
  /**
   * Why the proxy the manifest lists could not be read (the original was read instead):
   * `missing`, `changed` or `invalid`, as a look's `proxyFallbacks` give it.
   */
  proxyFailed?: string;
  /**
   * `proxy` or `original`.
   */
  source: string;
}
/**
 * One themeable role in the closed seed table.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TokenRole".
 */
export interface TokenRole {
  category: TokenCategory;
  kind: TokenKind;
  name: string;
}
/**
 * The transcript artifact (kv [`TRANSCRIPT_KV`]).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "Transcript".
 */
export interface Transcript {
  /**
   * BCP 47 (`en`, `pt-BR`).
   */
  language: string;
  models: TranscriptModels;
  segments: TranscriptSegment[];
  silences: MsSpan[];
  words: TranscriptWord[];
}
/**
 * The models that made the transcript (ids from the analyzer's manifest).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TranscriptModels".
 */
export interface TranscriptModels {
  aligner: string;
  asr: string;
  corrector: string;
}
/**
 * A segment (a sentence or a phrase): its time span and its word range `[first, end)`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TranscriptSegment".
 */
export interface TranscriptSegment {
  endMs: number;
  startMs: number;
  /**
   * @minItems 2
   * @maxItems 2
   */
  words: [number, number];
}
/**
 * One word: display `text`, its `spoken` form when number verbalisation changed it.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TranscriptWord".
 */
export interface TranscriptWord {
  /**
   * Confidence in [0, 1].
   */
  conf: number;
  endMs: number;
  /**
   * From the closed per-language filler list (`fin-speech`'s assembler).
   */
  filler: boolean;
  /**
   * Reserved for diarization (cut from v1, pl §1.3): always absent in kv 1. A present key
   * reads as `Some` whatever it holds (`null` included), so [`Transcript::validate`]
   * refuses it and a stored artifact never carries the key.
   */
  speaker?: string;
  spoken?: string;
  startMs: number;
  text: string;
  timing: WordTiming;
}
/**
 * A `transitions` entry.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TransitionContribution".
 */
export interface TransitionContribution {
  /**
   * At most 4, each naming an `assetRef` parameter.
   */
  inputs?: AssetInput[];
  /**
   * The bare kind, `[a-z][A-Za-z0-9]{0,63}`, not `crossfade` or `dissolve`; unique among the pack's shader kinds.
   */
  kind: string;
  /**
   * Its parameters, one `vec4f` slot each from byte 64 of binding 0, in this order.
   */
  params?: PackParam[];
  /**
   * At most 8, every one `same`; one `same` pass at `main` when absent.
   */
  passes?: StagePassContribution[];
  /**
   * `1`: stage ABI 1.
   */
  stageAbi: number;
  /**
   * At most 4 PNGs, 4,096² each and 64 MiB decoded in all.
   */
  textures?: StaticTexture[];
  /**
   * The package path of the WGSL module, written against `stage_abi_1.wgsl`.
   */
  wgsl: string;
}
/**
 * `tx.get` for a transaction that is not (or no longer) on its branch.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "TxSetAside".
 */
export interface TxSetAside {
  setAside: SetAside;
}
/**
 * The expression form's table.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiExprTable".
 */
export interface UiExprTable {
  maxDepth: number;
  maxNodes: number;
  ops: ExprOp[];
}
/**
 * `ui.notify` → `{}`: one of the calling plugin's toasts (`ui.surfaces.toasts`, by `id`), shown
 * to the people watching the job's project, labelled with the plugin; never into an agent's
 * session (fc §5.9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiNotify".
 */
export interface UiNotify {
  toast: string;
}
/**
 * `ui.render`: the surface (its `id` in `contributes.ui`) and the host context its declared
 * dependencies read, path → value, on `project`'s `branch` (a branch id; the host calls of the
 * render read that branch at its head). Decoded leniently (a field from a newer host is ignored).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiRender".
 */
export interface UiRender {
  /**
   * The ids of the reveal this render opens (8K Task 9, fc §5.15): checked again on the
   * branch when the person opened it; absent for any other render.
   */
  args?: {
    [k: string]: RevealArg;
  };
  branch: string;
  context?: {
    [k: string]: unknown;
  };
  project: string;
  surface: string;
}
/**
 * What a render answers: the surface's state document.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiRenderOut".
 */
export interface UiRenderOut {
  state: unknown;
}
/**
 * `ui.reveal` → `{}`: asks the clients of the people viewing the job's project and branch to show
 * one of the calling plugin's revealable surfaces (fc §5.15). Nothing about the surface comes
 * back.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiReveal".
 */
export interface UiReveal {
  args?: {
    [k: string]: RevealArg;
  };
  surface: string;
}
/**
 * fin-node's answer: each half names the contribution it selected, or why it fell back.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiSelection".
 */
export interface UiSelection {
  layout: ResolvedLayout;
  theme: ResolvedTheme;
}
/**
 * What finisherd asks fin-node's `Registry.uiSelection`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiSelectionRequest".
 */
export interface UiSelectionRequest {
  /**
   * The client's palette, which the base theme follows.
   */
  base: ThemeBase;
  /**
   * The winning value of `ui.layout` (`null` or absent: unset).
   */
  layout?: unknown;
  /**
   * Store folders (relative to the plugins directory) of the content packs offered here.
   */
  packs?: string[];
  /**
   * The surfaces the client can show; a layout's other surfaces are skipped. Absent: all kept.
   */
  surfaces?: string[];
  /**
   * The winning value of `ui.theme` (`null` or absent: unset).
   */
  theme?: unknown;
}
/**
 * A coordinate space and where it is drawn (fc §5.12).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiSpaceRow".
 */
export interface UiSpaceRow {
  name: string;
  /**
   * `preview` or `timeline`.
   */
  on: string;
}
/**
 * `ui.state.set` → `{}`: the state document of one of the calling plugin's surfaces (a status
 * item or pane that declares `state`), as JSON text, checked against the surface's schema and
 * 64 KiB (`UI_STATE_INVALID`). It is kept under the calling job's authority: what a command an
 * agent ran sets is never a person's (fc §5.4).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiStateSet".
 */
export interface UiStateSet {
  /**
   * The state document, as JSON text.
   */
  documentJson: string;
  surface: string;
}
/**
 * The closed tables of declarative surfaces, themes, dock zones, gestures, overlays, menus,
 * chords, and icons.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "UiTables".
 */
export interface UiTables {
  baseThemes: BaseThemesTable;
  chordKeys: string[];
  chordModifiers: string[];
  clipAs: string[];
  clipMarksMax: number;
  commandCategories: string[];
  contextIdPaths: string[];
  contextPaths: string[];
  dockZones: DockZone[];
  elements: string[];
  expr: UiExprTable;
  fieldKinds: string[];
  gestureOptions: string[];
  gestures: string[];
  handleShapes: string[];
  icons: string[];
  laneMarksMax: number;
  liveElements: string[];
  liveSources: string[];
  lockedTokens: LockedToken[];
  markShapes: string[];
  menuLocations: string[];
  panelEscapeChord: string;
  reservedChords: string[];
  reservedElements: string[];
  spaces: UiSpaceRow[];
  themeTokens: TokenRole[];
  toolbarZones: string[];
  trustActions: string[];
  version: number;
}
/**
 * `validateManifest`: the manifest when valid, else every violation.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ValidationReport".
 */
export interface ValidationReport {
  errors?: Invalid[];
  manifest?: Manifest;
  ok: boolean;
}
/**
 * What a window draws: the visible views within the budget, in pane order, and the rest.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ViewBudget".
 */
export interface ViewBudget {
  drawn: string[];
  skipped: ViewSkipped[];
}
/**
 * A view the budget skipped this frame, with the notice its pane shows.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ViewSkipped".
 */
export interface ViewSkipped {
  notice: string;
  pane: string;
}
/**
 * A view pane of one window, in pane order.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "ViewPane".
 */
export interface ViewPane {
  id: string;
  /**
   * A hidden pane draws nothing and does not count.
   */
  visible: boolean;
}
/**
 * `media.waveform` v1: the peaks of the asset whose content is `fingerprint`, which the cache
 * knows as `key`. A batch kind of one item, the fingerprint.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WaveParams".
 */
export interface WaveParams {
  /**
   * A project asset, through the job's `in/manifest.json`.
   */
  asset: string;
  /**
   * The branch whose head names the asset (`main` when absent). Host only.
   */
  branch?: string;
  /**
   * The vendor class the host expects the source's decoder to have (part of the key).
   */
  decoderClass: VendorClass;
  fingerprint: string;
  /**
   * [`wave_key`] of the fields above: the worker writes `out/<key>/`.
   */
  key: string;
  /**
   * The source's `pcm48` entry the host found (its input is in `in/pcm.json`).
   */
  pcmKey?: string;
  /**
   * The project that asked (host only).
   */
  projectId?: string;
}
/**
 * What `media.waveform` v1 answers for its item (the fingerprint), as the job row stores it. The
 * stored shape never changes (#571): the wire names `levels` `levelsTotal` as a job view or a
 * media answer leaves the server (the answer's `levels` lists them).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WaveResult".
 */
export interface WaveResult {
  /**
   * `peaks.bin`'s size.
   */
  bytes: number;
  /**
   * Frames of the 48 kHz signal the peaks cover.
   */
  frames: number;
  from: WaveFrom;
  key: string;
  /**
   * Levels in `peaks.bin` (5).
   */
  levels: number;
}
/**
 * What a resolved word range echoes: its indices, its display text (the words joined by one
 * space), its source span in milliseconds (the first word's start to the last word's end) and,
 * for a clip, that span on the timeline (exact rationals, held inside the clip's extent).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WordEcho".
 */
export interface WordEcho {
  /**
   * @minItems 2
   * @maxItems 2
   */
  sourceMs: [number, number];
  text: string;
  /**
   * @minItems 2
   * @maxItems 2
   */
  timeline?: [Rational, Rational];
  /**
   * @minItems 2
   * @maxItems 2
   */
  words: [number, number];
}
/**
 * Words `first` to `last` of a transcript, both inclusive.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WordRange".
 */
export interface WordRange {
  first: number;
  last: number;
}
/**
 * A media worker (spec §8.10; sp6 §3.5; plan 7C Decisions 8 and 19).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkerInput".
 */
export interface WorkerInput {
  /**
   * The font and media caches (read-only).
   */
  caches?: string[];
  /**
   * GPU device nodes and driver files (sub-project 6 adds them, 6B-1).
   */
  devices?: DeviceRule[];
  scope: WorkerScope;
  serverData: string;
  /**
   * A private temporary directory (read and write).
   */
  tmp: string;
}
/**
 * One declarative workflow contribution (`contributes.workflows[]`, fc §3.9).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowContribution".
 */
export interface WorkflowContribution {
  /**
   * `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
   */
  name: string;
  params: SchemaSubset;
  /**
   * Ordered sequence of 1 to 32 steps.
   */
  steps: WorkflowStep[];
  /**
   * A message key in the `en` catalogue.
   */
  title: string;
  /**
   * Optional automation triggers (human-enabled per project).
   */
  triggers?: WorkflowTrigger[];
}
/**
 * One step of a workflow: a server-side kernel command or one of the same plugin's `commands`,
 * with arguments in the closed JSON expression form.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowStep".
 */
export interface WorkflowStep {
  /**
   * Arguments keyed by name; each value is a closed [`WorkflowExpr`].
   */
  args?: {
    [k: string]: WorkflowExpr;
  };
  /**
   * Failure handling (`on.fail: stop | continue`); absent means `stop`.
   */
  on?: WorkflowStepOn;
  /**
   * Server-side kernel command id or `plugin:<same id>/<command>`.
   */
  run: string;
}
/**
 * Step error-handling options (`steps[].on`).
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowStepOn".
 */
export interface WorkflowStepOn {
  /**
   * What happens when a workflow step fails (`on.fail`, default `stop`).
   */
  fail?: "stop" | "continue";
}
/**
 * One trigger on a workflow (`triggers[]`, fc §3.9, Decision 13): human-enabled per project,
 * pinned with `{id, sha256}`, running on a new branch under `local:automation`.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WorkflowTrigger".
 */
export interface WorkflowTrigger {
  /**
   * Base branch policy (`event` default, or `main`; Decision 13).
   */
  base?: WorkflowTriggerBase;
  /**
   * Event that fires the workflow (`JobDone`, `BranchReady`, or `PostRender`).
   */
  event: HookEvent;
  /**
   * Optional equality filter on server-resolved event fields (e.g. `{"kind": "media.proxy"}`).
   */
  match?: {
    [k: string]: unknown;
  };
}
/**
 * The branches a write may change, by branch id (`br<n>`, `main`). The default guards
 * nothing.
 *
 * This interface was referenced by `FinCore`'s JSON-Schema
 * via the `definition` "WriteGuard".
 */
export interface WriteGuard {
  /**
   * When set, the only branches a write may change (`BRANCH_NOT_ALLOWED` otherwise). Absent
   * means no allow-list; `null` is refused, so a sender's bug cannot open the guard.
   */
  allowBranches?: string[];
  /**
   * The credential the write is made for (`agent:<id>`, `mcp:<id>`), refused once it has
   * been ended ([`end_credential`]); absent for `local` and `console`. `null` is refused.
   */
  credential?: string;
  /**
   * Branches no write may change (`BRANCH_PROTECTED`).
   */
  denyBranches?: string[];
}

/**
 * The schema version of the model and ops (fin-core's `SCHEMA_VERSION`): a client's `Tx.schemaVersion`.
 */
export const SCHEMA_VERSION = 15;
