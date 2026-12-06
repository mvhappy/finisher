/* eslint-disable */
/**
 * Generated from schema/fin-core.schema.json by packages/core-types/scripts/generate.mjs
 * (src/codegen/effect.ts): the Effect schemas of the RPC results, each checked against its generated type.
 * Do not edit by hand: change the Rust types and run `pnpm --filter @finisher/core-types generate`.
 */
import type * as T from "@finisher/core-types";
import { Schema, SchemaTransformation } from "effect";

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : never) : never;
/**
 * A value Rust has validated, passed through: any object, kept whole (its keys are never
 * dropped), typed as its generated type `name`. Its JSON Schema is the output conventions'
 * stored boundary (`x-stored`, #740): typed by that definition, its members outside the
 * conventions' rules (`STORED_DEFS` in `scripts/output-conventions.mjs` lists the names).
 */
export const stored = <A>(name: string): Schema.Codec<A> =>
  Schema.Record(Schema.String, Schema.Unknown)
    .check(Schema.makeFilter(() => true, { toJsonSchema: () => ({ "x-stored": name }) }))
    .pipe(Schema.decodeTo(Schema.Unknown, SchemaTransformation.passthrough({ strict: false }))) as unknown as Schema.Codec<A>;

export const ActorKindSchema = Schema.Literals(["user", "agent", "plugin", "system", "unknown"]);
export const actorKindMatches: Same<typeof ActorKindSchema.Type, T.ActorKind> = true;
export const IdRefSchema = Schema.String.check(Schema.isPattern(new RegExp("^([0-7][0-9A-HJKMNP-TV-Z]{25}|k1:[0-9a-f]{32})$", "u")));
export const idRefMatches: Same<typeof IdRefSchema.Type, T.IdRef> = true;
export const ActorSchema = Schema.Struct({
  call: Schema.optionalKey(IdRefSchema),
  kind: ActorKindSchema,
  session: Schema.optionalKey(IdRefSchema),
});
export const actorMatches: Same<typeof ActorSchema.Type, T.Actor> = true;
export const AdapterIdSchema = Schema.Struct({
  deviceId: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  driverMajor: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  vendorId: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const adapterIdMatches: Same<typeof AdapterIdSchema.Type, T.AdapterId> = true;
export const AdapterPickSchema = Schema.Union([Schema.Literal("onlyOne"), Schema.Literal("preferredType"), Schema.Literal("tieBreak"), Schema.Literal("software"), Schema.Literal("forced"), Schema.Literal("pinned"), Schema.Literal("softwareFallback")], { mode: "oneOf" });
export const adapterPickMatches: Same<typeof AdapterPickSchema.Type, T.AdapterPick> = true;
export const AdapterPinSourceSchema = Schema.Literals(["none", "env", "probe"]);
export const adapterPinSourceMatches: Same<typeof AdapterPinSourceSchema.Type, T.AdapterPinSource> = true;
export const AdvisoryActionSchema = Schema.Union([Schema.Literal("warn"), Schema.Literal("disable")], { mode: "oneOf" });
export const advisoryActionMatches: Same<typeof AdvisoryActionSchema.Type, T.AdvisoryAction> = true;
export const AgentModeSchema = Schema.Literals(["plan", "draft", "auto"]);
export const agentModeMatches: Same<typeof AgentModeSchema.Type, T.AgentMode> = true;
export const ApprovalKindSchema = Schema.Literals(["rule", "budget", "provider", "plugin"]);
export const approvalKindMatches: Same<typeof ApprovalKindSchema.Type, T.ApprovalKind> = true;
export const AssetKindSchema = Schema.Literals(["media", "image", "svg", "lottieTemplate", "font", "lut", "matte"]);
export const assetKindMatches: Same<typeof AssetKindSchema.Type, T.AssetKind> = true;
export const AssetRootSchema = Schema.Union([Schema.Struct({
  kind: Schema.Literal("project"),
}), Schema.Struct({
  id: Schema.String,
  kind: Schema.Literal("library"),
}), Schema.Struct({
  id: Schema.String,
  kind: Schema.Literal("folder"),
}), Schema.Struct({
  kind: Schema.Literal("legacy"),
})], { mode: "oneOf" });
export const assetRootMatches: Same<typeof AssetRootSchema.Type, T.AssetRoot> = true;
export const AssetLocationSchema = Schema.Struct({
  path: Schema.String,
  root: AssetRootSchema,
});
export const assetLocationMatches: Same<typeof AssetLocationSchema.Type, T.AssetLocation> = true;
export const AudioCodecSchema = Schema.Union([Schema.Literals(["aac", "opus", "mp3", "flac", "alac", "pcm", "ac3", "eac3"]), Schema.Literal("vorbis"), Schema.Literal("other")], { mode: "oneOf" });
export const audioCodecMatches: Same<typeof AudioCodecSchema.Type, T.AudioCodec> = true;
export const AudioProfileSchema = Schema.Literal("heAac");
export const audioProfileMatches: Same<typeof AudioProfileSchema.Type, T.AudioProfile> = true;
export const DirectionSchema = Schema.Literals(["decode", "encode"]);
export const directionMatches: Same<typeof DirectionSchema.Type, T.Direction> = true;
export const VendorClassSchema = Schema.Union([Schema.Literal("os"), Schema.Literal("gpu"), Schema.Literal("software"), Schema.Literal("plugin")], { mode: "oneOf" });
export const vendorClassMatches: Same<typeof VendorClassSchema.Type, T.VendorClass> = true;
export const CapBackendSchema = Schema.Struct({
  class: VendorClassSchema,
  direction: DirectionSchema,
  hw: Schema.Boolean,
  name: Schema.String,
});
export const capBackendMatches: Same<typeof CapBackendSchema.Type, T.CapBackend> = true;
export const CapLevelSchema = Schema.Union([Schema.Literals(["hw", "sw", "none"]), Schema.Literal("unknown")], { mode: "oneOf" });
export const capLevelMatches: Same<typeof CapLevelSchema.Type, T.CapLevel> = true;
export const BatchSchema = Schema.Literals(["6C", "6D", "6E", "6F", "6G"]);
export const batchMatches: Same<typeof BatchSchema.Type, T.Batch> = true;
export const GuidanceCodeSchema = Schema.Union([Schema.Literal("hevcExtensions"), Schema.Literal("av1Extension"), Schema.Literal("mediaFeaturePack"), Schema.Literal("ltscStoreCodecs"), Schema.Literal("gpuDriver"), Schema.Literal("codecPlugin"), Schema.Literal("laterBatch")], { mode: "oneOf" });
export const guidanceCodeMatches: Same<typeof GuidanceCodeSchema.Type, T.GuidanceCode> = true;
export const GuidanceSchema = Schema.Struct({
  batch: Schema.optionalKey(BatchSchema),
  code: GuidanceCodeSchema,
  direction: Schema.optionalKey(DirectionSchema),
  fix: Schema.String,
});
export const guidanceMatches: Same<typeof GuidanceSchema.Type, T.Guidance> = true;
export const AudioCodecCapsSchema = Schema.Struct({
  backends: Schema.mutable(Schema.Array(CapBackendSchema)),
  codec: AudioCodecSchema,
  decode: CapLevelSchema,
  encode: CapLevelSchema,
  guidance: Schema.optionalKey(Schema.mutable(Schema.Array(GuidanceSchema))),
  profile: Schema.optionalKey(AudioProfileSchema),
});
export const audioCodecCapsMatches: Same<typeof AudioCodecCapsSchema.Type, T.AudioCodecCaps> = true;
export const AudioInfoSchema = Schema.Struct({
  channels: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  sampleRate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const audioInfoMatches: Same<typeof AudioInfoSchema.Type, T.AudioInfo> = true;
export const AudioPlanSchema = stored<T.AudioPlan>("AudioPlan");
export const audioPlanMatches: Same<typeof AudioPlanSchema.Type, T.AudioPlan> = true;
export const AudioTrackInfoSchema = Schema.Struct({
  channels: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  codec: AudioCodecSchema,
  fourcc: Schema.String,
  padding: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  priming: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  sampleRate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  start: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
});
export const audioTrackInfoMatches: Same<typeof AudioTrackInfoSchema.Type, T.AudioTrackInfo> = true;
export const BasisSchema = Schema.Literals(["default", "env", "user"]);
export const basisMatches: Same<typeof BasisSchema.Type, T.Basis> = true;
export const BeatStateSchema = Schema.Struct({
  ageServerMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  check: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const beatStateMatches: Same<typeof BeatStateSchema.Type, T.BeatState> = true;
export const BranchStateSchema = Schema.Literals(["active", "archived", "merged"]);
export const branchStateMatches: Same<typeof BranchStateSchema.Type, T.BranchState> = true;
export const BranchViewSchema = Schema.Struct({
  author: Schema.String,
  display: Schema.String,
  forkSeq: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  head: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  id: Schema.String,
  name: Schema.String,
  parent: Schema.optionalKey(Schema.NullOr(Schema.String)),
  state: BranchStateSchema,
});
export const branchViewMatches: Same<typeof BranchViewSchema.Type, T.BranchView> = true;
export const CommittedTxSchema = stored<T.CommittedTx>("CommittedTx");
export const committedTxMatches: Same<typeof CommittedTxSchema.Type, T.CommittedTx> = true;
export const BranchCreatedSchema = Schema.Struct({
  branchInfo: BranchViewSchema,
  dryRun: Schema.Boolean,
  record: CommittedTxSchema,
});
export const branchCreatedMatches: Same<typeof BranchCreatedSchema.Type, T.BranchCreated> = true;
export const ReadOnlyReasonSchema = Schema.Union([Schema.Literals(["LEASE_HELD", "LEASE_LOST", "CHAIN_FORK", "CONFLICT_COPY", "NEWER_FORMAT", "OLD_LAYOUT", "IMPORT_ERROR", "CATCHING_UP", "DISCONNECTED"]), Schema.Literal("REMOTE_OWNER")], { mode: "oneOf" });
export const readOnlyReasonMatches: Same<typeof ReadOnlyReasonSchema.Type, T.ReadOnlyReason> = true;
export const BranchReadOnlySchema = Schema.Struct({
  reason: ReadOnlyReasonSchema,
  scope: Schema.String,
});
export const branchReadOnlyMatches: Same<typeof BranchReadOnlySchema.Type, T.BranchReadOnly> = true;
export const BranchStatusSchema = Schema.Struct({
  branch: Schema.String,
  exportedThrough: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  forkSeq: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  head: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  name: Schema.String,
  parent: Schema.optionalKey(Schema.NullOr(Schema.String)),
  readOnly: Schema.optionalKey(BranchReadOnlySchema),
  rewinds: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  state: BranchStateSchema,
});
export const branchStatusMatches: Same<typeof BranchStatusSchema.Type, T.BranchStatus> = true;
export const BusySchema = Schema.Struct({
  operation: Schema.String,
  sinceMs: Schema.Number.check(Schema.isInt()),
});
export const busyMatches: Same<typeof BusySchema.Type, T.Busy> = true;
export const CacheGcResultSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  evicted: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  freedBytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const cacheGcResultMatches: Same<typeof CacheGcResultSchema.Type, T.CacheGcResult> = true;
export const RecipeUsageSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  entriesTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const recipeUsageMatches: Same<typeof RecipeUsageSchema.Type, T.RecipeUsage> = true;
export const CacheStatusSchema = Schema.Struct({
  byRecipe: Schema.Record(Schema.String, RecipeUsageSchema),
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  capBytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  entriesTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  pinnedTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const cacheStatusMatches: Same<typeof CacheStatusSchema.Type, T.CacheStatus> = true;
export const NeighbourChangeSchema = Schema.Literals(["moved", "removed"]);
export const neighbourChangeMatches: Same<typeof NeighbourChangeSchema.Type, T.NeighbourChange> = true;
export const CauseSchema = Schema.Struct({
  author: Schema.optionalKey(Schema.String),
  change: NeighbourChangeSchema,
  neighbour: Schema.String,
  txId: Schema.String,
});
export const causeMatches: Same<typeof CauseSchema.Type, T.Cause> = true;
export const CheckSchema = Schema.Struct({
  details: Schema.Record(Schema.String, Schema.Unknown),
  name: Schema.String,
  ok: Schema.Boolean,
});
export const checkMatches: Same<typeof CheckSchema.Type, T.Check> = true;
export const ChromaSchema = Schema.Literals(["mono", "yuv420", "yuv422", "yuv444"]);
export const chromaMatches: Same<typeof ChromaSchema.Type, T.Chroma> = true;
export const ChromaSitingSchema = Schema.Union([Schema.Literal("unknown"), Schema.Literal("left"), Schema.Literal("center"), Schema.Literal("topLeft")], { mode: "oneOf" });
export const chromaSitingMatches: Same<typeof ChromaSitingSchema.Type, T.ChromaSiting> = true;
export const ProfileSchema = Schema.Union([Schema.Literal("baseline"), Schema.Literal("main"), Schema.Literal("high"), Schema.Literal("main10"), Schema.Literal("profile0"), Schema.Literal("profile2"), Schema.Literal("high10"), Schema.Literal("high422"), Schema.Literal("main422_10"), Schema.Literal("proRes422"), Schema.Literal("proRes4444"), Schema.Literal("other")], { mode: "oneOf" });
export const profileMatches: Same<typeof ProfileSchema.Type, T.Profile> = true;
export const VideoCodecSchema = Schema.Union([Schema.Literals(["av1", "h264", "hevc", "vp9", "vp8", "proRes"]), Schema.Literal("other")], { mode: "oneOf" });
export const videoCodecMatches: Same<typeof VideoCodecSchema.Type, T.VideoCodec> = true;
export const CodecCapsSchema = Schema.Struct({
  backends: Schema.mutable(Schema.Array(CapBackendSchema)),
  bitDepth: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255))),
  codec: VideoCodecSchema,
  decode: CapLevelSchema,
  encode: CapLevelSchema,
  guidance: Schema.optionalKey(Schema.mutable(Schema.Array(GuidanceSchema))),
  profile: Schema.optionalKey(ProfileSchema),
});
export const codecCapsMatches: Same<typeof CodecCapsSchema.Type, T.CodecCaps> = true;
export const MatrixSchema = Schema.Union([Schema.Literals(["bt709", "bt601", "unknown"]), Schema.Literal("bt2020Ncl"), Schema.Literal("identity")], { mode: "oneOf" });
export const matrixMatches: Same<typeof MatrixSchema.Type, T.Matrix> = true;
export const PrimariesSchema = Schema.Union([Schema.Literals(["bt709", "bt2020", "unknown"]), Schema.Literal("bt601_625"), Schema.Literal("bt601_525"), Schema.Literal("displayP3")], { mode: "oneOf" });
export const primariesMatches: Same<typeof PrimariesSchema.Type, T.Primaries> = true;
export const RangeSchema = Schema.Union([Schema.Literal("full"), Schema.Literal("limited")], { mode: "oneOf" });
export const rangeMatches: Same<typeof RangeSchema.Type, T.Range> = true;
export const TransferSchema = Schema.Union([Schema.Literals(["srgb", "linear", "unknown"]), Schema.Literal("bt709"), Schema.Literal("pq"), Schema.Literal("hlg")], { mode: "oneOf" });
export const transferMatches: Same<typeof TransferSchema.Type, T.Transfer> = true;
export const ColourTagsSchema = Schema.Struct({
  matrix: MatrixSchema,
  primaries: PrimariesSchema,
  range: RangeSchema,
  siting: ChromaSitingSchema,
  transfer: TransferSchema,
});
export const colourTagsMatches: Same<typeof ColourTagsSchema.Type, T.ColourTags> = true;
export const CommandAliasStateSchema = Schema.Literals(["live", "retired"]);
export const commandAliasStateMatches: Same<typeof CommandAliasStateSchema.Type, T.CommandAliasState> = true;
export const CommandAliasSchema = Schema.Struct({
  name: Schema.String,
  state: CommandAliasStateSchema,
});
export const commandAliasMatches: Same<typeof CommandAliasSchema.Type, T.CommandAlias> = true;
export const CommandOutcomeSchema = Schema.Union([Schema.Literal("accepted"), Schema.Literal("rebased"), Schema.Literal("conflict"), Schema.Literal("data")], { mode: "oneOf" });
export const commandOutcomeMatches: Same<typeof CommandOutcomeSchema.Type, T.CommandOutcome> = true;
export const CommitAnswerSchema = stored<T.CommitAnswer>("CommitAnswer");
export const commitAnswerMatches: Same<typeof CommitAnswerSchema.Type, T.CommitAnswer> = true;
export const CompactReportSchema = Schema.Struct({
  abandoned: Schema.mutable(Schema.Array(Schema.mutable(Schema.Tuple([Schema.String, Schema.String])))),
  deletedTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  finished: Schema.mutable(Schema.Array(Schema.String)),
  manifests: Schema.mutable(Schema.Array(Schema.String)),
  packsWritten: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  replaced: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  skipReason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  waiting: Schema.mutable(Schema.Array(Schema.mutable(Schema.Tuple([Schema.String, Schema.String])))),
});
export const compactReportMatches: Same<typeof CompactReportSchema.Type, T.CompactReport> = true;
export const PendingCompactionSchema = Schema.Struct({
  branch: Schema.optionalKey(Schema.NullOr(Schema.String)),
  graceEndsMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  manifest: Schema.String,
  reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
  state: Schema.String,
  writerId: Schema.optionalKey(Schema.NullOr(Schema.String)),
});
export const pendingCompactionMatches: Same<typeof PendingCompactionSchema.Type, T.PendingCompaction> = true;
export const CompactionStatusSchema = Schema.Struct({
  lastError: Schema.optionalKey(Schema.NullOr(Schema.String)),
  lastRunMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  pending: Schema.mutable(Schema.Array(PendingCompactionSchema)),
});
export const compactionStatusMatches: Same<typeof CompactionStatusSchema.Type, T.CompactionStatus> = true;
export const ConflictSchema = Schema.Struct({
  againstTx: Schema.optionalKey(Schema.NullOr(Schema.String)),
  details: Schema.optionalKey(Schema.Record(Schema.String, Schema.Unknown)),
  fix: Schema.String,
  opIndex: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  reason: Schema.String,
  txId: Schema.String,
});
export const conflictMatches: Same<typeof ConflictSchema.Type, T.Conflict> = true;
export const PurposeSchema = Schema.Literals(["diagnostics", "training"]);
export const purposeMatches: Same<typeof PurposeSchema.Type, T.Purpose> = true;
export const PurposesSchema = Schema.mutable(Schema.Array(PurposeSchema).check(Schema.isUnique()));
export const purposesMatches: Same<typeof PurposesSchema.Type, T.Purposes> = true;
export const SwitchSchema = Schema.Literals(["on", "off"]);
export const switchMatches: Same<typeof SwitchSchema.Type, T.Switch> = true;
export const TrainingStateSchema = Schema.Literals(["on", "off", "undecided"]);
export const trainingStateMatches: Same<typeof TrainingStateSchema.Type, T.TrainingState> = true;
export const ConsentStateSchema = Schema.Struct({
  basis: BasisSchema,
  diagnostics: SwitchSchema,
  doNotTrack: Schema.Boolean,
  envPurposes: PurposesSchema,
  rev: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  training: TrainingStateSchema,
});
export const consentStateMatches: Same<typeof ConsentStateSchema.Type, T.ConsentState> = true;
export const ContainerKindSchema = Schema.Union([Schema.Literal("mp4"), Schema.Literal("mov"), Schema.Literal("webm"), Schema.Literal("matroska")], { mode: "oneOf" });
export const containerKindMatches: Same<typeof ContainerKindSchema.Type, T.ContainerKind> = true;
export const ContentLightSchema = Schema.Struct({
  maxCll: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  maxFall: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
});
export const contentLightMatches: Same<typeof ContentLightSchema.Type, T.ContentLight> = true;
export const ContributionKindSchema = Schema.Union([Schema.Literals(["fontCatalogs", "captionStyles", "commands", "hooks", "skills", "prompts", "roles", "rubrics", "analyzers", "providers", "codecBackends", "matteProducers", "audioProcessors", "luts", "effects", "transitions", "lottieTemplates", "formatTemplates", "exportPresets", "qaProfiles", "duckingRules", "editPresets", "ui.surfaces", "ui.inspectors", "ui.overlays", "ui.railItems", "ui.menus", "ui.keybindings", "ui.keymaps", "ui.themes", "ui.layouts", "ui.panels", "ui.handles", "ui.tools", "ui.overlays.clip", "ui.editors", "ui.surfaces.cards", "agentProviders", "slots", "fileCommands", "embedders"]), Schema.Literal("generators"), Schema.Literal("settings"), Schema.Literal("profiles"), Schema.Literal("suggestions"), Schema.Literal("workflows")], { mode: "oneOf" });
export const contributionKindMatches: Same<typeof ContributionKindSchema.Type, T.ContributionKind> = true;
export const CopyPathSchema = Schema.Literals(["copy", "zeroCopy"]);
export const copyPathMatches: Same<typeof CopyPathSchema.Type, T.CopyPath> = true;
export const CoreErrorSchema = Schema.Struct({
  class: Schema.optionalKey(Schema.String),
  code: Schema.String,
  details: Schema.Record(Schema.String, Schema.Unknown),
  fix: Schema.optionalKey(Schema.String),
  message: Schema.String,
});
export const coreErrorMatches: Same<typeof CoreErrorSchema.Type, T.CoreError> = true;
export const CostBasisSchema = Schema.Union([Schema.Literal("unknown"), Schema.Literal("reported"), Schema.Literal("priced"), Schema.Literal("subscription")], { mode: "oneOf" });
export const costBasisMatches: Same<typeof CostBasisSchema.Type, T.CostBasis> = true;
export const JournalStateSchema = Schema.Literals(["off", "on", "suspended"]);
export const journalStateMatches: Same<typeof JournalStateSchema.Type, T.JournalState> = true;
export const ProjectPolicySchema = Schema.Literals(["default", "never", "unknown"]);
export const projectPolicyMatches: Same<typeof ProjectPolicySchema.Type, T.ProjectPolicy> = true;
export const DiagnosticsReportSchema = Schema.Struct({
  blobBytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  blobs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  byKind: Schema.Record(Schema.String, Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  byProject: Schema.Record(Schema.String, ProjectPolicySchema),
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  code: Schema.optionalKey(Schema.String),
  consent: ConsentStateSchema,
  droppedTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  filesTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  newestAt: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  oldestAt: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  skippedUnknownProject: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  state: JournalStateSchema,
});
export const diagnosticsReportMatches: Same<typeof DiagnosticsReportSchema.Type, T.DiagnosticsReport> = true;
export const DisplaySizeSchema = Schema.Struct({
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const displaySizeMatches: Same<typeof DisplaySizeSchema.Type, T.DisplaySize> = true;
export const DolbyVisionSchema = Schema.Struct({
  baseLayer: Schema.Boolean,
  compatibility: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255)),
  enhancementLayer: Schema.Boolean,
  level: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255)),
  profile: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255)),
  rpu: Schema.Boolean,
});
export const dolbyVisionMatches: Same<typeof DolbyVisionSchema.Type, T.DolbyVision> = true;
export const ExclusionReasonSchema = Schema.Union([Schema.Literal("openFailed"), Schema.Literal("failed"), Schema.Literal("hung")], { mode: "oneOf" });
export const exclusionReasonMatches: Same<typeof ExclusionReasonSchema.Type, T.ExclusionReason> = true;
export const DroppedDecoderSchema = Schema.Struct({
  backend: Schema.String,
  class: VendorClassSchema,
  codec: VideoCodecSchema,
  reason: ExclusionReasonSchema,
});
export const droppedDecoderMatches: Same<typeof DroppedDecoderSchema.Type, T.DroppedDecoder> = true;
export const ExportQualitySchema = Schema.Struct({
  at: Schema.String,
  guidance: Schema.optionalKey(GuidanceSchema),
  pass: Schema.Boolean,
  psnr: Schema.Number,
  ssim: Schema.Number,
});
export const exportQualityMatches: Same<typeof ExportQualitySchema.Type, T.ExportQuality> = true;
export const EncoderCapsSchema = Schema.Struct({
  adapter: Schema.optionalKey(AdapterIdSchema),
  backend: Schema.String,
  class: VendorClassSchema,
  codec: VideoCodecSchema,
  envId: Schema.optionalKey(Schema.String),
  exportQuality: Schema.optionalKey(ExportQualitySchema),
  hw: Schema.Boolean,
  intraFps: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  intraOnly: Schema.Boolean,
  sessionLimit: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
});
export const encoderCapsMatches: Same<typeof EncoderCapsSchema.Type, T.EncoderCaps> = true;
export const EntryStatusSchema = Schema.Union([Schema.Literal("willMerge"), Schema.Literal("alreadyPresent"), Schema.Literal("dropped"), Schema.Literal("excluded"), Schema.Literal("dependsOnSkipped"), Schema.Literal("conflict")], { mode: "oneOf" });
export const entryStatusMatches: Same<typeof EntryStatusSchema.Type, T.EntryStatus> = true;
export const ExcludedEncoderSchema = Schema.Struct({
  backend: Schema.String,
  class: VendorClassSchema,
  code: Schema.String,
  codec: VideoCodecSchema,
  reason: ExclusionReasonSchema,
});
export const excludedEncoderMatches: Same<typeof ExcludedEncoderSchema.Type, T.ExcludedEncoder> = true;
export const ExportFileSchema = Schema.Struct({
  external: Schema.Boolean,
  name: Schema.optionalKey(Schema.String),
  path: Schema.optionalKey(Schema.String),
});
export const exportFileMatches: Same<typeof ExportFileSchema.Type, T.ExportFile> = true;
export const FellBackSchema = Schema.Struct({
  code: Schema.String,
  from: Schema.String,
  to: Schema.String,
});
export const fellBackMatches: Same<typeof FellBackSchema.Type, T.FellBack> = true;
export const RationalSchema = Schema.String.check(Schema.isPattern(new RegExp("^(0|-?[1-9]\\d*(/([2-9]\\d*|1\\d+))?)$", "u")));
export const rationalMatches: Same<typeof RationalSchema.Type, T.Rational> = true;
export const PlanSampleSchema = Schema.Struct({
  at: RationalSchema,
  blake3: Schema.String,
});
export const planSampleMatches: Same<typeof PlanSampleSchema.Type, T.PlanSample> = true;
export const RenderPurposeSchema = Schema.Union([Schema.Literal("export"), Schema.Literal("qaRender")], { mode: "oneOf" });
export const renderPurposeMatches: Same<typeof RenderPurposeSchema.Type, T.RenderPurpose> = true;
export const LoudnessMeasuredSchema = Schema.Struct({
  integrated: Schema.optionalKey(Schema.Number),
  range: Schema.Number,
  samplePeak: Schema.optionalKey(Schema.Number),
  truePeak: Schema.optionalKey(Schema.Number),
});
export const loudnessMeasuredMatches: Same<typeof LoudnessMeasuredSchema.Type, T.LoudnessMeasured> = true;
export const LoudnessTargetSchema = Schema.Struct({
  integrated: Schema.optionalKey(Schema.Number),
  truePeak: Schema.optionalKey(Schema.Number),
});
export const loudnessTargetMatches: Same<typeof LoudnessTargetSchema.Type, T.LoudnessTarget> = true;
export const ReportLoudnessSchema = Schema.Struct({
  after: LoudnessMeasuredSchema,
  before: LoudnessMeasuredSchema,
  ceiling: Schema.optionalKey(Schema.Number),
  gainDb: Schema.Number,
  limited: Schema.Boolean,
  target: Schema.optionalKey(LoudnessTargetSchema),
});
export const reportLoudnessMatches: Same<typeof ReportLoudnessSchema.Type, T.ReportLoudness> = true;
export const ReportAudioSchema = Schema.Struct({
  bitrate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  channels: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  codec: AudioCodecSchema,
  encoder: Schema.String,
  loudness: ReportLoudnessSchema,
  priming: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  rate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const reportAudioMatches: Same<typeof ReportAudioSchema.Type, T.ReportAudio> = true;
export const ReportDigestsSchema = Schema.Struct({
  mix: Schema.String,
  plan: Schema.String,
  render: Schema.String,
});
export const reportDigestsMatches: Same<typeof ReportDigestsSchema.Type, T.ReportDigests> = true;
export const ReportRangeSchema = Schema.Struct({
  from: RationalSchema,
  to: RationalSchema,
});
export const reportRangeMatches: Same<typeof ReportRangeSchema.Type, T.ReportRange> = true;
export const FrameQualitySchema = Schema.Struct({
  psnr: Schema.optionalKey(Schema.Number),
  ssim: Schema.Number,
});
export const frameQualityMatches: Same<typeof FrameQualitySchema.Type, T.FrameQuality> = true;
export const ReportVerifySchema = Schema.Struct({
  first: FrameQualitySchema,
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  last: FrameQualitySchema,
  loudnessLu: Schema.optionalKey(Schema.Number),
  samples: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const reportVerifyMatches: Same<typeof ReportVerifySchema.Type, T.ReportVerify> = true;
export const QualityWorstSchema = Schema.Struct({
  psnr: Schema.Number,
  ssim: Schema.Number,
});
export const qualityWorstMatches: Same<typeof QualityWorstSchema.Type, T.QualityWorst> = true;
export const ReportVideoSchema = Schema.Struct({
  bitrate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  class: VendorClassSchema,
  codec: VideoCodecSchema,
  encoder: Schema.String,
  hw: Schema.Boolean,
  level: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255))),
  profile: ProfileSchema,
  qualified: Schema.optionalKey(QualityWorstSchema),
});
export const reportVideoMatches: Same<typeof ReportVideoSchema.Type, T.ReportVideo> = true;
export const SizeSchema = Schema.Struct({
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const sizeMatches: Same<typeof SizeSchema.Type, T.Size> = true;
export const TemplatePackSchema = Schema.Struct({
  id: Schema.String,
  version: Schema.String,
});
export const templatePackMatches: Same<typeof TemplatePackSchema.Type, T.TemplatePack> = true;
export const TemplateRefSchema = Schema.Struct({
  name: Schema.String,
  pack: Schema.optionalKey(TemplatePackSchema),
  version: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const templateRefMatches: Same<typeof TemplateRefSchema.Type, T.TemplateRef> = true;
export const ExportReportSchema = Schema.Struct({
  audio: ReportAudioSchema,
  audioVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  avOffsetSamples: Schema.Number,
  blake3: Schema.String,
  branch: Schema.String,
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  digests: ReportDigestsSchema,
  duration: RationalSchema,
  fellBack: Schema.mutable(Schema.Array(FellBackSchema)),
  file: ExportFileSchema,
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  planSamples: Schema.mutable(Schema.Array(PlanSampleSchema)),
  purpose: RenderPurposeSchema,
  range: ReportRangeSchema,
  rate: RationalSchema,
  renderVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  rev: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  size: SizeSchema,
  template: TemplateRefSchema,
  textEngine: Schema.optionalKey(Schema.String),
  verify: ReportVerifySchema,
  video: ReportVideoSchema,
  warnings: Schema.mutable(Schema.Array(CoreErrorSchema)),
});
export const exportReportMatches: Same<typeof ExportReportSchema.Type, T.ExportReport> = true;
export const FeatureIdSchema = Schema.String;
export const featureIdMatches: Same<typeof FeatureIdSchema.Type, T.FeatureId> = true;
export const FileDirectionSchema = Schema.Union([Schema.Literal("import"), Schema.Literal("export"), Schema.Literal("publish")], { mode: "oneOf" });
export const fileDirectionMatches: Same<typeof FileDirectionSchema.Type, T.FileDirection> = true;
export const FilePlacedAtSchema = Schema.Struct({
  external: Schema.Boolean,
  name: Schema.optionalKey(Schema.String),
  path: Schema.optionalKey(Schema.String),
});
export const filePlacedAtMatches: Same<typeof FilePlacedAtSchema.Type, T.FilePlacedAt> = true;
export const FilePlacedSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  mediaType: Schema.String,
  name: Schema.String,
  placed: FilePlacedAtSchema,
});
export const filePlacedMatches: Same<typeof FilePlacedSchema.Type, T.FilePlaced> = true;
export const FileStateSchema = Schema.Union([Schema.Struct({
  kind: Schema.Literal("cached"),
}), Schema.Struct({
  kind: Schema.Literal("missing"),
}), Schema.Struct({
  kind: Schema.Literal("queued"),
}), Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  kind: Schema.Literal("fetching"),
  total: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
}), Schema.Struct({
  kind: Schema.Literal("failed"),
  reason: Schema.String,
  retryAt: Schema.Number.check(Schema.isInt()),
})], { mode: "oneOf" });
export const fileStateMatches: Same<typeof FileStateSchema.Type, T.FileState> = true;
export const PixelFormatSchema = Schema.Union([Schema.Literals(["rgba8", "rgba16f"]), Schema.Literal("nv12"), Schema.Literal("p010"), Schema.Literal("i420"), Schema.Literal("i420p10"), Schema.Literal("i422"), Schema.Literal("i422p10"), Schema.Literal("i444"), Schema.Literal("i444p10")], { mode: "oneOf" });
export const pixelFormatMatches: Same<typeof PixelFormatSchema.Type, T.PixelFormat> = true;
export const FirstFrameSchema = Schema.Struct({
  format: PixelFormatSchema,
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const firstFrameMatches: Same<typeof FirstFrameSchema.Type, T.FirstFrame> = true;
export const FontFaceSchema = Schema.Struct({
  family: Schema.String,
  index: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  italic: Schema.Boolean,
  scripts: Schema.mutable(Schema.Array(Schema.String)),
  weight: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
});
export const fontFaceMatches: Same<typeof FontFaceSchema.Type, T.FontFace> = true;
export const FontFailedSchema = Schema.Struct({
  key: Schema.String,
  reason: Schema.String,
  retryAt: Schema.Number.check(Schema.isInt()),
  sha256: Schema.String,
});
export const fontFailedMatches: Same<typeof FontFailedSchema.Type, T.FontFailed> = true;
export const FontFetchingSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  key: Schema.String,
  sha256: Schema.String,
  total: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const fontFetchingMatches: Same<typeof FontFetchingSchema.Type, T.FontFetching> = true;
export const FontFormatSchema = Schema.Literals(["ttf", "otf", "ttc"]);
export const fontFormatMatches: Same<typeof FontFormatSchema.Type, T.FontFormat> = true;
export const FontFileSchema = Schema.Struct({
  faces: Schema.mutable(Schema.Array(FontFaceSchema)),
  format: FontFormatSchema,
  sha256: Schema.String,
  size: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const fontFileMatches: Same<typeof FontFileSchema.Type, T.FontFile> = true;
export const FontFileStatusSchema = Schema.Struct({
  cache: FileStateSchema,
  entry: Schema.optionalKey(Schema.String),
  family: Schema.String,
  italic: Schema.Boolean,
  keys: Schema.mutable(Schema.Array(Schema.String)),
  sha256: Schema.String,
  size: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  style: Schema.optionalKey(Schema.String),
  weight: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
});
export const fontFileStatusMatches: Same<typeof FontFileStatusSchema.Type, T.FontFileStatus> = true;
export const FontMissingSchema = Schema.Struct({
  key: Schema.String,
  reason: Schema.String,
  sha256: Schema.String,
});
export const fontMissingMatches: Same<typeof FontMissingSchema.Type, T.FontMissing> = true;
export const OpSchema = stored<T.Op>("Op");
export const opMatches: Same<typeof OpSchema.Type, T.Op> = true;
export const FontsPlanSchema = Schema.Struct({
  notes: Schema.mutable(Schema.Array(CoreErrorSchema)),
  ops: Schema.mutable(Schema.Array(OpSchema)),
});
export const fontsPlanMatches: Same<typeof FontsPlanSchema.Type, T.FontsPlan> = true;
export const FontsStatusSchema = Schema.Struct({
  autoFetch: Schema.Boolean,
  catalogVersion: Schema.String,
  damaged: Schema.Struct({
  class: Schema.optionalKey(Schema.String),
  code: Schema.String,
  details: Schema.Record(Schema.String, Schema.Unknown),
  fix: Schema.optionalKey(Schema.String),
  message: Schema.String,
}),
  files: Schema.mutable(Schema.Array(FontFileStatusSchema)),
});
export const fontsStatusMatches: Same<typeof FontsStatusSchema.Type, T.FontsStatus> = true;
export const FontsSummarySchema = Schema.Struct({
  failed: Schema.mutable(Schema.Array(FontFailedSchema)),
  fetching: Schema.mutable(Schema.Array(FontFetchingSchema)),
  missing: Schema.mutable(Schema.Array(FontMissingSchema)),
});
export const fontsSummaryMatches: Same<typeof FontsSummarySchema.Type, T.FontsSummary> = true;
export const FramePlanSchema = stored<T.FramePlan>("FramePlan");
export const framePlanMatches: Same<typeof FramePlanSchema.Type, T.FramePlan> = true;
export const FsAccessSchema = Schema.Literals(["read", "readWrite"]);
export const fsAccessMatches: Same<typeof FsAccessSchema.Type, T.FsAccess> = true;
export const FsScopeSchema = Schema.Literal("pluginData");
export const fsScopeMatches: Same<typeof FsScopeSchema.Type, T.FsScope> = true;
export const GenerationSchema = Schema.Struct({
  incarnation: Schema.String,
  n: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const generationMatches: Same<typeof GenerationSchema.Type, T.Generation> = true;
export const GestureSchema = Schema.Literals(["point", "drag", "rect", "path", "range", "pick"]);
export const gestureMatches: Same<typeof GestureSchema.Type, T.Gesture> = true;
export const GpuAdapterSchema = Schema.Struct({
  adaptersSeen: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  backend: Schema.String,
  device: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  deviceType: Schema.String,
  driverId: Schema.optionalKey(Schema.String),
  driverMajor: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  name: Schema.String,
  pick: AdapterPickSchema,
  pinSource: AdapterPinSourceSchema,
  pinned: Schema.Boolean,
  software: Schema.Boolean,
  vendor: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const gpuAdapterMatches: Same<typeof GpuAdapterSchema.Type, T.GpuAdapter> = true;
export const HarnessSchema = Schema.Literals(["builtin", "claudeCode", "codex", "fake", "plugin"]);
export const harnessMatches: Same<typeof HarnessSchema.Type, T.Harness> = true;
export const MasteringDisplaySchema = Schema.Struct({
  maxLuminance: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  minLuminance: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  primaries: Schema.mutable(Schema.Tuple([Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535))])), Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535))])), Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535))]))])),
  whitePoint: Schema.mutable(Schema.Tuple([Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)), Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535))])),
});
export const masteringDisplayMatches: Same<typeof MasteringDisplaySchema.Type, T.MasteringDisplay> = true;
export const HdrInfoSchema = Schema.Struct({
  contentLight: Schema.optionalKey(ContentLightSchema),
  dolbyVision: Schema.optionalKey(DolbyVisionSchema),
  mastering: Schema.optionalKey(MasteringDisplaySchema),
});
export const hdrInfoMatches: Same<typeof HdrInfoSchema.Type, T.HdrInfo> = true;
export const HdrSourceSchema = Schema.Union([Schema.Literal("container"), Schema.Literal("sei"), Schema.Literal("containerAndSei")], { mode: "oneOf" });
export const hdrSourceMatches: Same<typeof HdrSourceSchema.Type, T.HdrSource> = true;
export const HistoryLogSchema = Schema.Struct({
  generation: GenerationSchema,
  head: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  records: Schema.mutable(Schema.Array(CommittedTxSchema)),
});
export const historyLogMatches: Same<typeof HistoryLogSchema.Type, T.HistoryLog> = true;
export const LandedSchema = Schema.Struct({
  after: Schema.optionalKey(Schema.String),
  at: RationalSchema,
  before: Schema.optionalKey(Schema.String),
  frame: Schema.optionalKey(Schema.Number.check(Schema.isInt())),
  track: Schema.String,
});
export const landedMatches: Same<typeof LandedSchema.Type, T.Landed> = true;
export const PlacementOutcomeSchema = Schema.Literals(["clean", "relocated", "conflict"]);
export const placementOutcomeMatches: Same<typeof PlacementOutcomeSchema.Type, T.PlacementOutcome> = true;
export const PlacementSchema = Schema.Struct({
  causes: Schema.optionalKey(Schema.mutable(Schema.Array(CauseSchema))),
  item: Schema.String,
  landed: Schema.optionalKey(LandedSchema),
  opIndex: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  outcome: PlacementOutcomeSchema,
  txId: Schema.String,
});
export const placementMatches: Same<typeof PlacementSchema.Type, T.Placement> = true;
export const HistoryResultSchema = Schema.Struct({
  committed: Schema.mutable(Schema.Array(CommittedTxSchema)),
  dryRun: Schema.Boolean,
  noOp: Schema.optionalKey(Schema.String),
  origins: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  placements: Schema.optionalKey(Schema.mutable(Schema.Array(PlacementSchema))),
  undone: Schema.mutable(Schema.Array(Schema.String)),
});
export const historyResultMatches: Same<typeof HistoryResultSchema.Type, T.HistoryResult> = true;
export const HookEventSchema = Schema.Literals(["SessionStart", "SessionEnd", "UserPrompt", "PreCommand", "PostCommand", "BranchReady", "PreMerge", "PostMerge", "PreRender", "PostRender", "JobDone", "Approval", "Notification"]);
export const hookEventMatches: Same<typeof HookEventSchema.Type, T.HookEvent> = true;
export const HookHarnessSchema = Schema.Union([HarnessSchema, Schema.String]);
export const hookHarnessMatches: Same<typeof HookHarnessSchema.Type, T.HookHarness> = true;
export const HookModeSchema = Schema.Union([AgentModeSchema, Schema.String]);
export const hookModeMatches: Same<typeof HookModeSchema.Type, T.HookMode> = true;
export const HookProjectSchema = Schema.Struct({
  dir: Schema.optionalKey(Schema.String),
  id: Schema.String,
});
export const hookProjectMatches: Same<typeof HookProjectSchema.Type, T.HookProject> = true;
export const HookReplySchema = Schema.Union([Schema.Struct({
  reply: Schema.Literal("allow"),
}), Schema.Struct({
  reason: Schema.String,
  reply: Schema.Literal("block"),
}), Schema.Struct({
  reply: Schema.Literal("context"),
  text: Schema.String,
})], { mode: "oneOf" });
export const hookReplyMatches: Same<typeof HookReplySchema.Type, T.HookReply> = true;
export const HookSessionSchema = Schema.Struct({
  harness: HookHarnessSchema,
  id: Schema.String,
  mode: HookModeSchema,
  role: Schema.String,
  rootBranch: Schema.optionalKey(Schema.String),
});
export const hookSessionMatches: Same<typeof HookSessionSchema.Type, T.HookSession> = true;
export const HookRequestSchema = Schema.Struct({
  event: HookEventSchema,
  payload: Schema.Unknown,
  project: Schema.optionalKey(HookProjectSchema),
  session: Schema.optionalKey(HookSessionSchema),
  v: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const hookRequestMatches: Same<typeof HookRequestSchema.Type, T.HookRequest> = true;
export const IgnoredTrackSchema = Schema.Struct({
  handler: Schema.String,
  id: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const ignoredTrackMatches: Same<typeof IgnoredTrackSchema.Type, T.IgnoredTrack> = true;
export const ImageInfoSchema = Schema.Struct({
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const imageInfoMatches: Same<typeof ImageInfoSchema.Type, T.ImageInfo> = true;
export const IncompatibleSchema = Schema.Struct({
  host: Schema.String,
  missing: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  wanted: Schema.String,
});
export const incompatibleMatches: Same<typeof IncompatibleSchema.Type, T.Incompatible> = true;
export const ItemKindSchema = Schema.Union([Schema.Literals(["clip", "caption", "graphic", "image", "adjustment", "nested"]), Schema.Literal("generator")], { mode: "oneOf" });
export const itemKindMatches: Same<typeof ItemKindSchema.Type, T.ItemKind> = true;
export const NameSchema = Schema.String.check(Schema.isPattern(new RegExp("^[a-z][A-Za-z0-9_./-]{0,63}$", "u")));
export const nameMatches: Same<typeof NameSchema.Type, T.Name> = true;
export const JobEncoderSchema = Schema.Struct({
  backend: NameSchema,
  codec: NameSchema,
  hw: Schema.Boolean,
});
export const jobEncoderMatches: Same<typeof JobEncoderSchema.Type, T.JobEncoder> = true;
export const ResolutionBucketSchema = Schema.Literals(["sd", "hd720", "hd1080", "qhd", "uhd4k", "uhd8k"]);
export const resolutionBucketMatches: Same<typeof ResolutionBucketSchema.Type, T.ResolutionBucket> = true;
export const JobMediaSchema = Schema.Struct({
  backend: NameSchema,
  cacheHit: Schema.Boolean,
  codec: NameSchema,
  copyPath: CopyPathSchema,
  encoder: Schema.optionalKey(JobEncoderSchema),
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  hw: Schema.Boolean,
  resolution: ResolutionBucketSchema,
  rtFactorMilli: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const jobMediaMatches: Same<typeof JobMediaSchema.Type, T.JobMedia> = true;
export const LeaseStateSchema = Schema.Union([Schema.Struct({
  epoch: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  state: Schema.Literal("held"),
}), Schema.Struct({
  ageServerMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  epoch: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  holder: Schema.String,
  state: Schema.Literal("heldElsewhere"),
}), Schema.Struct({
  epoch: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  holder: Schema.String,
  state: Schema.Literal("stale"),
}), Schema.Struct({
  reason: Schema.String,
  state: Schema.Literal("lost"),
})], { mode: "oneOf" });
export const leaseStateMatches: Same<typeof LeaseStateSchema.Type, T.LeaseState> = true;
export const ListenClippedSchema = Schema.Struct({
  firstAt: Schema.optionalKey(RationalSchema),
  samples: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const listenClippedMatches: Same<typeof ListenClippedSchema.Type, T.ListenClipped> = true;
export const ListenJobStatsSchema = Schema.Struct({
  media: Schema.optionalKey(JobMediaSchema),
  sourcesDecoded: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  sourcesFromCache: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const listenJobStatsMatches: Same<typeof ListenJobStatsSchema.Type, T.ListenJobStats> = true;
export const ListenMomentSchema = Schema.Struct({
  at: RationalSchema,
  shortTerm: Schema.Number,
});
export const listenMomentMatches: Same<typeof ListenMomentSchema.Type, T.ListenMoment> = true;
export const ListenNoteSchema = Schema.Union([Schema.Struct({
  asset: Schema.String,
  code: Schema.Literal("missingSource"),
  reason: Schema.String,
}), Schema.Struct({
  code: Schema.Literal("STRETCH_EXTREME"),
  item: Schema.String,
  speed: RationalSchema,
}), Schema.Struct({
  code: Schema.Literal("skippedEffect"),
  effect: Schema.String,
  item: Schema.String,
  kind: Schema.String,
}), Schema.Struct({
  asset: Schema.String,
  code: Schema.Literal("nonFinite"),
  samples: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
})], { mode: "oneOf" });
export const listenNoteMatches: Same<typeof ListenNoteSchema.Type, T.ListenNote> = true;
export const ListenSpanSchema = Schema.Struct({
  from: RationalSchema,
  to: RationalSchema,
});
export const listenSpanMatches: Same<typeof ListenSpanSchema.Type, T.ListenSpan> = true;
export const ListenStatsSchema = Schema.Struct({
  clipped: ListenClippedSchema,
  integrated: Schema.optionalKey(Schema.Number),
  loudest: Schema.mutable(Schema.Array(ListenMomentSchema)),
  range: Schema.Number,
  samplePeak: Schema.optionalKey(Schema.Number),
  silences: Schema.mutable(Schema.Array(ListenSpanSchema)),
  truePeak: Schema.optionalKey(Schema.Number),
});
export const listenStatsMatches: Same<typeof ListenStatsSchema.Type, T.ListenStats> = true;
export const ListenTrackSchema = Schema.Struct({
  stats: ListenStatsSchema,
  track: Schema.String,
});
export const listenTrackMatches: Same<typeof ListenTrackSchema.Type, T.ListenTrack> = true;
export const ListenResultSchema = Schema.Struct({
  from: RationalSchema,
  mix: ListenStatsSchema,
  notes: Schema.mutable(Schema.Array(ListenNoteSchema)),
  rev: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  stats: ListenJobStatsSchema,
  timeline: Schema.String,
  to: RationalSchema,
  tracks: Schema.mutable(Schema.Array(ListenTrackSchema)),
});
export const listenResultMatches: Same<typeof ListenResultSchema.Type, T.ListenResult> = true;
export const NeedsNewerHostSchema = Schema.Struct({
  keys: Schema.mutable(Schema.Array(Schema.String)),
});
export const needsNewerHostMatches: Same<typeof NeedsNewerHostSchema.Type, T.NeedsNewerHost> = true;
export const NodeExcludedSchema = Schema.Struct({
  node: Schema.String,
  wanted: Schema.String,
});
export const nodeExcludedMatches: Same<typeof NodeExcludedSchema.Type, T.NodeExcluded> = true;
export const PlatformSchema = Schema.Literals(["darwin-arm64", "darwin-x64", "linux-x64", "linux-arm64", "win32-x64", "win32-arm64"]);
export const platformMatches: Same<typeof PlatformSchema.Type, T.Platform> = true;
export const PlatformExcludedSchema = Schema.Struct({
  platform: PlatformSchema,
  platforms: Schema.mutable(Schema.Array(Schema.Union([PlatformSchema, Schema.String]))),
});
export const platformExcludedMatches: Same<typeof PlatformExcludedSchema.Type, T.PlatformExcluded> = true;
export const PluginKindSchema = Schema.Union([Schema.Literal("content"), Schema.Literal("code")], { mode: "oneOf" });
export const pluginKindMatches: Same<typeof PluginKindSchema.Type, T.PluginKind> = true;
export const ListingSchema = Schema.Struct({
  id: Schema.String,
  incompatible: Schema.optionalKey(IncompatibleSchema),
  kind: Schema.Union([PluginKindSchema, Schema.String]),
  latest: Schema.String,
  license: Schema.String,
  needsNewerHost: Schema.optionalKey(NeedsNewerHostSchema),
  nodeExcluded: Schema.optionalKey(NodeExcludedSchema),
  platformExcluded: Schema.optionalKey(PlatformExcludedSchema),
  registryId: Schema.String,
  versions: Schema.mutable(Schema.Array(Schema.String)),
});
export const listingMatches: Same<typeof ListingSchema.Type, T.Listing> = true;
export const LookNoticeReasonSchema = Schema.Literal("originalOffline");
export const lookNoticeReasonMatches: Same<typeof LookNoticeReasonSchema.Type, T.LookNoticeReason> = true;
export const LookNoticeSchema = Schema.Struct({
  asset: Schema.String,
  message: Schema.String,
  reason: LookNoticeReasonSchema,
});
export const lookNoticeMatches: Same<typeof LookNoticeSchema.Type, T.LookNotice> = true;
export const LookProxyFallbackSchema = Schema.Struct({
  asset: Schema.String,
  reason: Schema.String,
});
export const lookProxyFallbackMatches: Same<typeof LookProxyFallbackSchema.Type, T.LookProxyFallback> = true;
export const LookSourceSchema = Schema.Union([Schema.Literal("proxy"), Schema.Literal("original")], { mode: "oneOf" });
export const lookSourceMatches: Same<typeof LookSourceSchema.Type, T.LookSource> = true;
export const LookFrameSchema = Schema.Struct({
  at: RationalSchema,
  file: Schema.String,
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  notices: Schema.optionalKey(Schema.mutable(Schema.Array(LookNoticeSchema))),
  plan: Schema.String,
  proxyFallbacks: Schema.optionalKey(Schema.mutable(Schema.Array(LookProxyFallbackSchema))),
  source: LookSourceSchema,
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const lookFrameMatches: Same<typeof LookFrameSchema.Type, T.LookFrame> = true;
export const LookSkippedSchema = Schema.Struct({
  at: RationalSchema,
  code: Schema.String,
  details: Schema.Unknown,
  drawn: Schema.optionalKey(Schema.Boolean),
  item: Schema.String,
  kind: ItemKindSchema,
});
export const lookSkippedMatches: Same<typeof LookSkippedSchema.Type, T.LookSkipped> = true;
export const LookStatsSchema = Schema.Struct({
  deviceReused: Schema.Boolean,
  media: Schema.optionalKey(JobMediaSchema),
  sourcesOpened: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  sourcesReused: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  workerJobs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const lookStatsMatches: Same<typeof LookStatsSchema.Type, T.LookStats> = true;
export const LookResultSchema = Schema.Struct({
  adapter: GpuAdapterSchema,
  frames: Schema.mutable(Schema.Array(LookFrameSchema)),
  rev: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  skipped: Schema.mutable(Schema.Array(LookSkippedSchema)),
  stats: LookStatsSchema,
});
export const lookResultMatches: Same<typeof LookResultSchema.Type, T.LookResult> = true;
export const SlotSpecSchema = Schema.Struct({
  id: Schema.String,
  kind: Schema.String,
});
export const slotSpecMatches: Same<typeof SlotSpecSchema.Type, T.SlotSpec> = true;
export const LottieInfoSchema = Schema.Struct({
  duration: RationalSchema,
  fonts: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  rate: RationalSchema,
  slots: Schema.optionalKey(Schema.mutable(Schema.Array(SlotSpecSchema))),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const lottieInfoMatches: Same<typeof LottieInfoSchema.Type, T.LottieInfo> = true;
export const LutInfoSchema = Schema.Struct({
  size: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const lutInfoMatches: Same<typeof LutInfoSchema.Type, T.LutInfo> = true;
export const MarkSchema = Schema.Struct({
  endMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  index: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  startMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  text: Schema.optionalKey(Schema.String),
});
export const markMatches: Same<typeof MarkSchema.Type, T.Mark> = true;
export const MarkSetSchema = Schema.Literals(["words", "segments", "silences", "fillers"]);
export const markSetMatches: Same<typeof MarkSetSchema.Type, T.MarkSet> = true;
export const MarksSchema = Schema.Struct({
  fromMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  marks: Schema.mutable(Schema.Array(MarkSchema)),
  set: MarkSetSchema,
  step: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  toMs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  total: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const marksMatches: Same<typeof MarksSchema.Type, T.Marks> = true;
export const MatteEncodeResultSchema = Schema.Struct({
  backend: Schema.String,
  codec: VideoCodecSchema,
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const matteEncodeResultMatches: Same<typeof MatteEncodeResultSchema.Type, T.MatteEncodeResult> = true;
export const WorkerSandboxSchema = Schema.Union([Schema.Literal("none"), Schema.Literal("landlock"), Schema.Literal("worker")], { mode: "oneOf" });
export const workerSandboxMatches: Same<typeof WorkerSandboxSchema.Type, T.WorkerSandbox> = true;
export const WorkerInfoSchema = Schema.Struct({
  qualityCheck: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  renderVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  sandbox: WorkerSandboxSchema,
  shaderDigest: Schema.optionalKey(Schema.String),
  version: Schema.String,
});
export const workerInfoMatches: Same<typeof WorkerInfoSchema.Type, T.WorkerInfo> = true;
export const MediaCapabilitiesSchema = Schema.Struct({
  audio: Schema.mutable(Schema.Array(AudioCodecCapsSchema)),
  codecs: Schema.mutable(Schema.Array(CodecCapsSchema)),
  dropped: Schema.optionalKey(Schema.mutable(Schema.Array(DroppedDecoderSchema))),
  encoders: Schema.mutable(Schema.Array(EncoderCapsSchema)),
  excluded: Schema.optionalKey(Schema.mutable(Schema.Array(ExcludedEncoderSchema))),
  gpu: Schema.optionalKey(Schema.NullOr(GpuAdapterSchema)),
  provisional: Schema.optionalKey(Schema.Boolean),
  worker: WorkerInfoSchema,
});
export const mediaCapabilitiesMatches: Same<typeof MediaCapabilitiesSchema.Type, T.MediaCapabilities> = true;
export const RotationSchema = Schema.Literals([0, 90, 180, 270]);
export const rotationMatches: Same<typeof RotationSchema.Type, T.Rotation> = true;
export const VideoTrackInfoSchema = Schema.Struct({
  bitDepth: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255)),
  chroma: ChromaSchema,
  codec: VideoCodecSchema,
  coded: SizeSchema,
  colour: ColourTagsSchema,
  display: SizeSchema,
  fourcc: Schema.String,
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  hdr: Schema.optionalKey(HdrInfoSchema),
  icc: Schema.optionalKey(Schema.Boolean),
  level: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255))),
  nominalRate: RationalSchema,
  pixelAspect: RationalSchema,
  profile: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(255))),
  rotation: RotationSchema,
  vfr: Schema.Boolean,
});
export const videoTrackInfoMatches: Same<typeof VideoTrackInfoSchema.Type, T.VideoTrackInfo> = true;
export const MediaInfoSchema = Schema.Struct({
  audio: Schema.optionalKey(AudioTrackInfoSchema),
  container: ContainerKindSchema,
  duration: RationalSchema,
  fragmented: Schema.optionalKey(Schema.Boolean),
  ignored: Schema.optionalKey(Schema.mutable(Schema.Array(IgnoredTrackSchema))),
  video: Schema.optionalKey(VideoTrackInfoSchema),
});
export const mediaInfoMatches: Same<typeof MediaInfoSchema.Type, T.MediaInfo> = true;
export const MergeReportSchema = Schema.Struct({
  committed: Schema.mutable(Schema.Array(CommittedTxSchema)),
  dryRun: Schema.Boolean,
  excluded: Schema.mutable(Schema.Array(ConflictSchema)),
  mergeId: Schema.String,
  merged: Schema.mutable(Schema.Array(Schema.String)),
  notIncluded: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  origins: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  placements: Schema.optionalKey(Schema.mutable(Schema.Array(PlacementSchema))),
  present: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  skipped: Schema.mutable(Schema.Array(ConflictSchema)),
  sourceState: BranchStateSchema,
});
export const mergeReportMatches: Same<typeof MergeReportSchema.Type, T.MergeReport> = true;
export const ModelChoiceEventSchema = Schema.Struct({
  chosen: Schema.Boolean,
  id: Schema.String,
  plugin: Schema.String,
  sha256: Schema.String,
});
export const modelChoiceEventMatches: Same<typeof ModelChoiceEventSchema.Type, T.ModelChoiceEvent> = true;
export const ModelStateSchema = Schema.Literals(["fetching", "verifying", "ready", "failed"]);
export const modelStateMatches: Same<typeof ModelStateSchema.Type, T.ModelState> = true;
export const ModelEventSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  error: Schema.optionalKey(CoreErrorSchema),
  id: Schema.String,
  received: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  sha256: Schema.String,
  state: ModelStateSchema,
  verified: Schema.optionalKey(Schema.String),
});
export const modelEventMatches: Same<typeof ModelEventSchema.Type, T.ModelEvent> = true;
export const OriginSchema = Schema.String;
export const originMatches: Same<typeof OriginSchema.Type, T.Origin> = true;
export const PatchRecordSchema = stored<T.PatchRecord>("PatchRecord");
export const patchRecordMatches: Same<typeof PatchRecordSchema.Type, T.PatchRecord> = true;
export const PcmDecoderSchema = Schema.Struct({
  backend: Schema.String,
  class: VendorClassSchema,
});
export const pcmDecoderMatches: Same<typeof PcmDecoderSchema.Type, T.PcmDecoder> = true;
export const PcmLayoutSchema = Schema.Literals(["mono", "stereo"]);
export const pcmLayoutMatches: Same<typeof PcmLayoutSchema.Type, T.PcmLayout> = true;
export const PcmRecipeSchema = Schema.Union([Schema.Literal("pcm48"), Schema.Literal("pcm16m")], { mode: "oneOf" });
export const pcmRecipeMatches: Same<typeof PcmRecipeSchema.Type, T.PcmRecipe> = true;
export const PcmResultSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  chunks: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  decoder: PcmDecoderSchema,
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  key: Schema.String,
  layout: PcmLayoutSchema,
  recipe: PcmRecipeSchema,
  sourceChannels: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  sourceRate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const pcmResultMatches: Same<typeof PcmResultSchema.Type, T.PcmResult> = true;
export const SecretModeSchema = Schema.Union([Schema.Literal("brokered"), Schema.Literal("raw")], { mode: "oneOf" });
export const secretModeMatches: Same<typeof SecretModeSchema.Type, T.SecretMode> = true;
export const PermissionSchema = Schema.Union([Schema.Struct({
  perm: Schema.Literal("project:read"),
}), Schema.Struct({
  perm: Schema.Literal("project:write"),
}), Schema.Struct({
  perm: Schema.Literal("media:read"),
}), Schema.Struct({
  perm: Schema.Literal("media:file"),
}), Schema.Struct({
  perm: Schema.Literal("jobs:submit"),
}), Schema.Struct({
  perm: Schema.Literal("gpu"),
}), Schema.Struct({
  origins: Schema.mutable(Schema.Array(OriginSchema)),
  perm: Schema.Literal("net"),
}), Schema.Struct({
  mode: SecretModeSchema,
  names: Schema.mutable(Schema.Array(Schema.String)),
  perm: Schema.Literal("secrets"),
}), Schema.Struct({
  access: FsAccessSchema,
  perm: Schema.Literal("fs"),
  scope: FsScopeSchema,
}), Schema.Struct({
  hooks: Schema.mutable(Schema.Array(Schema.String)),
  perm: Schema.Literal("hooks:observe"),
}), Schema.Struct({
  hooks: Schema.mutable(Schema.Array(Schema.String)),
  perm: Schema.Literal("hooks:modify"),
})], { mode: "oneOf" });
export const permissionMatches: Same<typeof PermissionSchema.Type, T.Permission> = true;
export const SchemaSubsetSchema = Schema.Record(Schema.String, Schema.Unknown);
export const schemaSubsetMatches: Same<typeof SchemaSubsetSchema.Type, T.SchemaSubset> = true;
export const PluginCommandInfoSchema = Schema.Struct({
  aliases: Schema.optionalKey(Schema.mutable(Schema.Array(CommandAliasSchema))),
  args: SchemaSubsetSchema,
  command: Schema.String,
  name: Schema.String,
  plugin: Schema.String,
  timeoutS: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  title: Schema.String,
  writes: Schema.Boolean,
});
export const pluginCommandInfoMatches: Same<typeof PluginCommandInfoSchema.Type, T.PluginCommandInfo> = true;
export const PluginCommandListSchema = Schema.Struct({
  commands: Schema.mutable(Schema.Array(PluginCommandInfoSchema)),
  digest: Schema.String,
});
export const pluginCommandListMatches: Same<typeof PluginCommandListSchema.Type, T.PluginCommandList> = true;
export const PluginFileImportedSchema = Schema.Struct({
  dryRun: Schema.optionalKey(Schema.Boolean),
  ops: Schema.optionalKey(Schema.mutable(Schema.Array(OpSchema))),
  outcome: CommandOutcomeSchema,
  rev: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  txId: Schema.optionalKey(Schema.String),
});
export const pluginFileImportedMatches: Same<typeof PluginFileImportedSchema.Type, T.PluginFileImported> = true;
export const PluginFileInfoSchema = Schema.Struct({
  accepts: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  args: SchemaSubsetSchema,
  command: Schema.String,
  direction: FileDirectionSchema,
  name: Schema.String,
  plugin: Schema.String,
  produces: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  timeoutS: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  title: Schema.String,
});
export const pluginFileInfoMatches: Same<typeof PluginFileInfoSchema.Type, T.PluginFileInfo> = true;
export const PluginFileListSchema = Schema.Struct({
  commands: Schema.mutable(Schema.Array(PluginFileInfoSchema)),
  digest: Schema.String,
});
export const pluginFileListMatches: Same<typeof PluginFileListSchema.Type, T.PluginFileList> = true;
export const PluginFileRunResultSchema = Schema.Union([Schema.Struct({
  direction: Schema.Literal("import"),
  result: PluginFileImportedSchema,
}), Schema.Struct({
  direction: Schema.Literal("export"),
  files: Schema.mutable(Schema.Array(FilePlacedSchema)),
})], { mode: "oneOf" });
export const pluginFileRunResultMatches: Same<typeof PluginFileRunResultSchema.Type, T.PluginFileRunResult> = true;
export const SeveritySchema = Schema.Literals(["low", "medium", "high", "critical"]);
export const severityMatches: Same<typeof SeveritySchema.Type, T.Severity> = true;
export const SignedAdvisorySchema = Schema.Struct({
  action: AdvisoryActionSchema,
  id: Schema.String,
  plugin: Schema.String,
  severity: SeveritySchema,
  signedBy: Schema.String,
  summary: Schema.String,
  url: Schema.optionalKey(Schema.String),
  versionRange: Schema.String,
});
export const signedAdvisoryMatches: Same<typeof SignedAdvisorySchema.Type, T.SignedAdvisory> = true;
export const VersionInfoSchema = Schema.Struct({
  bytesUnpacked: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  hostApi: Schema.String,
  kind: Schema.Union([PluginKindSchema, Schema.String]),
  length: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  license: Schema.String,
  manifestSha256: Schema.String,
  needsNewerHost: Schema.optionalKey(NeedsNewerHostSchema),
  node: Schema.optionalKey(Schema.String),
  permissionsDigest: Schema.String,
  platforms: Schema.mutable(Schema.Array(Schema.Union([PlatformSchema, Schema.String]))),
  requires: Schema.optionalKey(Schema.mutable(Schema.Array(FeatureIdSchema))),
  sha256: Schema.String,
  target: Schema.String,
  version: Schema.String,
  yanked: Schema.Boolean,
});
export const versionInfoMatches: Same<typeof VersionInfoSchema.Type, T.VersionInfo> = true;
export const PluginInfoSchema = Schema.Struct({
  advisories: Schema.mutable(Schema.Array(SignedAdvisorySchema)),
  id: Schema.String,
  registryId: Schema.String,
  versions: Schema.mutable(Schema.Array(VersionInfoSchema)),
});
export const pluginInfoMatches: Same<typeof PluginInfoSchema.Type, T.PluginInfo> = true;
export const UiContributionsSchema = stored<T.UiContributions>("UiContributions");
export const uiContributionsMatches: Same<typeof UiContributionsSchema.Type, T.UiContributions> = true;
export const PluginUiSchema = Schema.Struct({
  id: Schema.String,
  kinds: Schema.mutable(Schema.Array(ContributionKindSchema)),
  ui: UiContributionsSchema,
  version: Schema.String,
});
export const pluginUiMatches: Same<typeof PluginUiSchema.Type, T.PluginUi> = true;
export const UiActionRefSchema = Schema.Struct({
  actionRef: Schema.String,
  command: Schema.String,
  inputs: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  items: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))))),
  pointer: Schema.String,
});
export const uiActionRefMatches: Same<typeof UiActionRefSchema.Type, T.UiActionRef> = true;
export const PluginUiActionsSchema = Schema.Struct({
  actions: Schema.mutable(Schema.Array(UiActionRefSchema)),
});
export const pluginUiActionsMatches: Same<typeof PluginUiActionsSchema.Type, T.PluginUiActions> = true;
export const PluginUiCardSchema = Schema.Struct({
  actions: Schema.mutable(Schema.Array(UiActionRefSchema)),
  command: Schema.String,
  documentJson: Schema.String,
  plugin: Schema.String,
});
export const pluginUiCardMatches: Same<typeof PluginUiCardSchema.Type, T.PluginUiCard> = true;
export const UiSkipReasonSchema = Schema.Union([Schema.Literal("kindUnsupported"), Schema.Literal("UI_TOOL_GESTURE_UNSUPPORTED"), Schema.Literal("surfaceAbsent")], { mode: "oneOf" });
export const uiSkipReasonMatches: Same<typeof UiSkipReasonSchema.Type, T.UiSkipReason> = true;
export const UiSkippedSchema = Schema.Struct({
  gesture: Schema.optionalKey(GestureSchema),
  kind: Schema.optionalKey(ContributionKindSchema),
  layout: Schema.optionalKey(Schema.String),
  plugin: Schema.String,
  reason: UiSkipReasonSchema,
  surface: Schema.String,
  tool: Schema.optionalKey(Schema.String),
});
export const uiSkippedMatches: Same<typeof UiSkippedSchema.Type, T.UiSkipped> = true;
export const PluginUiContributionsSchema = Schema.Struct({
  digest: Schema.String,
  plugins: Schema.mutable(Schema.Array(PluginUiSchema)),
  skipped: Schema.mutable(Schema.Array(UiSkippedSchema)),
});
export const pluginUiContributionsMatches: Same<typeof PluginUiContributionsSchema.Type, T.PluginUiContributions> = true;
export const UiEditRecordSchema = Schema.Struct({
  plugin: Schema.String,
  setAt: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  setBy: Schema.String,
});
export const uiEditRecordMatches: Same<typeof UiEditRecordSchema.Type, T.UiEditRecord> = true;
export const PluginUiEditListSchema = Schema.Struct({
  records: Schema.mutable(Schema.Array(UiEditRecordSchema)),
});
export const pluginUiEditListMatches: Same<typeof PluginUiEditListSchema.Type, T.PluginUiEditList> = true;
export const PluginUiRenderResultSchema = Schema.Struct({
  actions: Schema.optionalKey(Schema.mutable(Schema.Array(UiActionRefSchema))),
  documentJson: Schema.optionalKey(Schema.String),
});
export const pluginUiRenderResultMatches: Same<typeof PluginUiRenderResultSchema.Type, T.PluginUiRenderResult> = true;
export const RevealArgSchema = Schema.Union([Schema.String, Schema.mutable(Schema.Array(Schema.String))]);
export const revealArgMatches: Same<typeof RevealArgSchema.Type, T.RevealArg> = true;
export const RevealModeSchema = Schema.Literals(["open", "suggest"]);
export const revealModeMatches: Same<typeof RevealModeSchema.Type, T.RevealMode> = true;
export const UiOriginSchema = Schema.Literals(["person", "agent", "other"]);
export const uiOriginMatches: Same<typeof UiOriginSchema.Type, T.UiOrigin> = true;
export const PluginUiStreamItemSchema = Schema.Union([Schema.Struct({
  kind: Schema.Literal("toast"),
  origin: UiOriginSchema,
  plugin: Schema.String,
  projectId: Schema.String,
  toast: Schema.String,
}), Schema.Struct({
  args: Schema.optionalKey(Schema.Record(Schema.String, RevealArgSchema)),
  branch: Schema.String,
  kind: Schema.Literal("reveal"),
  mode: RevealModeSchema,
  origin: UiOriginSchema,
  plugin: Schema.String,
  projectId: Schema.String,
  reveal: Schema.String,
  surface: Schema.String,
}), Schema.Struct({
  branch: Schema.String,
  documentJson: Schema.String,
  kind: Schema.Literal("stateChanged"),
  plugin: Schema.String,
  projectId: Schema.String,
  surface: Schema.String,
})], { mode: "oneOf" });
export const pluginUiStreamItemMatches: Same<typeof PluginUiStreamItemSchema.Type, T.PluginUiStreamItem> = true;
export const PreflightReportSchema = Schema.Struct({
  refusals: Schema.mutable(Schema.Array(CoreErrorSchema)),
  warnings: Schema.mutable(Schema.Array(CoreErrorSchema)),
});
export const preflightReportMatches: Same<typeof PreflightReportSchema.Type, T.PreflightReport> = true;
export const VideoInfoSchema = Schema.Struct({
  display: Schema.optionalKey(DisplaySizeSchema),
  height: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  pixelAspect: Schema.optionalKey(RationalSchema),
  rate: RationalSchema,
  rotation: Schema.optionalKey(RotationSchema),
  width: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const videoInfoMatches: Same<typeof VideoInfoSchema.Type, T.VideoInfo> = true;
export const ProbeSchema = Schema.Struct({
  audio: Schema.optionalKey(AudioInfoSchema),
  contentHash: Schema.optionalKey(Schema.String),
  duration: Schema.optionalKey(RationalSchema),
  fingerprint: Schema.String,
  font: Schema.optionalKey(FontFileSchema),
  image: Schema.optionalKey(ImageInfoSchema),
  kind: AssetKindSchema,
  lottie: Schema.optionalKey(LottieInfoSchema),
  lut: Schema.optionalKey(LutInfoSchema),
  media: Schema.optionalKey(MediaInfoSchema),
  size: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  svgFonts: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String))),
  video: Schema.optionalKey(VideoInfoSchema),
});
export const probeMatches: Same<typeof ProbeSchema.Type, T.Probe> = true;
export const ProbeFailureSchema = Schema.Struct({
  code: Schema.String,
  details: Schema.optionalKey(Schema.Unknown),
  message: Schema.String,
});
export const probeFailureMatches: Same<typeof ProbeFailureSchema.Type, T.ProbeFailure> = true;
export const ProbeDeepResultSchema = Schema.Struct({
  asset: Schema.String,
  backend: Schema.optionalKey(Schema.String),
  class: Schema.optionalKey(VendorClassSchema),
  codec: VideoCodecSchema,
  decodable: Schema.Boolean,
  failure: Schema.optionalKey(ProbeFailureSchema),
  fingerprint: Schema.String,
  firstFrame: Schema.optionalKey(FirstFrameSchema),
  hdr: Schema.optionalKey(HdrInfoSchema),
  hdrSource: Schema.optionalKey(HdrSourceSchema),
  hw: Schema.optionalKey(Schema.Boolean),
  media: Schema.optionalKey(JobMediaSchema),
});
export const probeDeepResultMatches: Same<typeof ProbeDeepResultSchema.Type, T.ProbeDeepResult> = true;
export const QuarantineSummarySchema = Schema.Struct({
  count: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  origins: Schema.mutable(Schema.Array(Schema.String)),
  reasons: Schema.Record(Schema.String, Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
});
export const quarantineSummaryMatches: Same<typeof QuarantineSummarySchema.Type, T.QuarantineSummary> = true;
export const ReadOnlySchema = Schema.Struct({
  fix: Schema.String,
  reason: ReadOnlyReasonSchema,
});
export const readOnlyMatches: Same<typeof ReadOnlySchema.Type, T.ReadOnly> = true;
export const StatusWarningSchema = Schema.Struct({
  code: Schema.String,
  details: Schema.optionalKey(Schema.Record(Schema.String, Schema.Unknown)),
  fix: Schema.optionalKey(Schema.String),
  message: Schema.String,
});
export const statusWarningMatches: Same<typeof StatusWarningSchema.Type, T.StatusWarning> = true;
export const StorageKindSchema = Schema.Literals(["local", "network", "sync:dropbox", "sync:syncthing", "sync:icloud", "sync:onedrive", "sync:googledrive", "sync:unknown"]);
export const storageKindMatches: Same<typeof StorageKindSchema.Type, T.StorageKind> = true;
export const ProjectStatusSchema = Schema.Struct({
  beat: BeatStateSchema,
  branches: Schema.mutable(Schema.Array(BranchStatusSchema)),
  compaction: CompactionStatusSchema,
  exportError: Schema.optionalKey(Schema.NullOr(CoreErrorSchema)),
  foreign: Schema.mutable(Schema.Array(Schema.String)),
  importError: Schema.optionalKey(Schema.NullOr(CoreErrorSchema)),
  incarnation: Schema.String,
  lastExportMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  leases: Schema.Record(Schema.String, LeaseStateSchema),
  pending: Schema.mutable(Schema.Array(Schema.String)),
  projectId: Schema.String,
  quarantine: QuarantineSummarySchema,
  readOnly: Schema.optionalKey(Schema.NullOr(ReadOnlySchema)),
  relays: Schema.optionalKey(Schema.Record(Schema.String, Schema.String)),
  storage: StorageKindSchema,
  storageWarning: Schema.optionalKey(Schema.NullOr(Schema.String)),
  unknownBranches: Schema.mutable(Schema.Array(Schema.String)),
  waiting: Schema.mutable(Schema.Array(Schema.String)),
  warnings: Schema.mutable(Schema.Array(StatusWarningSchema)),
});
export const projectStatusMatches: Same<typeof ProjectStatusSchema.Type, T.ProjectStatus> = true;
export const RefreshedSchema = Schema.Struct({
  asset: Schema.String,
  branch: Schema.String,
  refreshedAt: Schema.Number.check(Schema.isInt()),
  txId: Schema.String,
});
export const refreshedMatches: Same<typeof RefreshedSchema.Type, T.Refreshed> = true;
export const ProjectStatusViewSchema = Schema.Struct({
  autoRefreshed: Schema.optionalKey(Schema.mutable(Schema.Array(RefreshedSchema))),
  beat: BeatStateSchema,
  branches: Schema.mutable(Schema.Array(BranchStatusSchema)),
  busy: Schema.optionalKey(Schema.NullOr(BusySchema)),
  compaction: CompactionStatusSchema,
  exportError: Schema.optionalKey(Schema.NullOr(CoreErrorSchema)),
  fonts: Schema.optionalKey(FontsSummarySchema),
  foreign: Schema.mutable(Schema.Array(Schema.String)),
  importError: Schema.optionalKey(Schema.NullOr(CoreErrorSchema)),
  incarnation: Schema.String,
  lastExportMs: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt()))),
  leases: Schema.Record(Schema.String, LeaseStateSchema),
  pending: Schema.mutable(Schema.Array(Schema.String)),
  projectId: Schema.String,
  quarantine: QuarantineSummarySchema,
  readOnly: Schema.optionalKey(Schema.NullOr(ReadOnlySchema)),
  relays: Schema.optionalKey(Schema.Record(Schema.String, Schema.String)),
  storage: StorageKindSchema,
  storageWarning: Schema.optionalKey(Schema.NullOr(Schema.String)),
  unknownBranches: Schema.mutable(Schema.Array(Schema.String)),
  waiting: Schema.mutable(Schema.Array(Schema.String)),
  warnings: Schema.mutable(Schema.Array(StatusWarningSchema)),
});
export const projectStatusViewMatches: Same<typeof ProjectStatusViewSchema.Type, T.ProjectStatusView> = true;
export const PromptBudgetSchema = Schema.Struct({
  modelCallsPerRun: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  moneyMicros: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  tokens: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  toolCallsPerRun: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  wallMs: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
});
export const promptBudgetMatches: Same<typeof PromptBudgetSchema.Type, T.PromptBudget> = true;
export const PromptDefaultSchema = Schema.Union([Schema.Number.check(Schema.isInt()), Schema.String.check(Schema.isMaxLength(2000))]);
export const promptDefaultMatches: Same<typeof PromptDefaultSchema.Type, T.PromptDefault> = true;
export const ProxyAudioCodecSchema = Schema.Literal("opus");
export const proxyAudioCodecMatches: Same<typeof ProxyAudioCodecSchema.Type, T.ProxyAudioCodec> = true;
export const ProxyAudioSchema = Schema.Struct({
  bitrate: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  codec: ProxyAudioCodecSchema,
  priming: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const proxyAudioMatches: Same<typeof ProxyAudioSchema.Type, T.ProxyAudio> = true;
export const ProxyAudioSkippedSchema = Schema.Struct({
  code: Schema.String,
});
export const proxyAudioSkippedMatches: Same<typeof ProxyAudioSkippedSchema.Type, T.ProxyAudioSkipped> = true;
export const ProxyCodecSchema = Schema.Union([Schema.Literal("h264"), Schema.Literal("av1")], { mode: "oneOf" });
export const proxyCodecMatches: Same<typeof ProxyCodecSchema.Type, T.ProxyCodec> = true;
export const ProxyFallbackSchema = Schema.Struct({
  from: Schema.String,
  reason: Schema.String,
  to: Schema.String,
});
export const proxyFallbackMatches: Same<typeof ProxyFallbackSchema.Type, T.ProxyFallback> = true;
export const ProxyTierSchema = Schema.Union([Schema.Literal("540"), Schema.Literal("1080")], { mode: "oneOf" });
export const proxyTierMatches: Same<typeof ProxyTierSchema.Type, T.ProxyTier> = true;
export const ToneMappedSchema = Schema.Union([Schema.Literal("os"), Schema.Literal("shader")], { mode: "oneOf" });
export const toneMappedMatches: Same<typeof ToneMappedSchema.Type, T.ToneMapped> = true;
export const ProxyResultSchema = Schema.Struct({
  audio: Schema.optionalKey(ProxyAudioSchema),
  audioSkipped: Schema.optionalKey(ProxyAudioSkippedSchema),
  backend: Schema.String,
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  class: VendorClassSchema,
  codec: ProxyCodecSchema,
  decoder: Schema.String,
  fellBack: Schema.optionalKey(Schema.mutable(Schema.Array(ProxyFallbackSchema))),
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  key: Schema.String,
  size: SizeSchema,
  tier: ProxyTierSchema,
  toneMapped: Schema.optionalKey(ToneMappedSchema),
});
export const proxyResultMatches: Same<typeof ProxyResultSchema.Type, T.ProxyResult> = true;
export const ProxyTierStatusSchema = Schema.Struct({
  code: Schema.optionalKey(Schema.String),
  codec: Schema.optionalKey(ProxyCodecSchema),
  job: Schema.optionalKey(Schema.String),
  key: Schema.optionalKey(Schema.String),
  state: Schema.String,
  tier: ProxyTierSchema,
});
export const proxyTierStatusMatches: Same<typeof ProxyTierStatusSchema.Type, T.ProxyTierStatus> = true;
export const ProxyStatusSchema = Schema.Struct({
  asset: Schema.String,
  fingerprint: Schema.String,
  tiers: Schema.mutable(Schema.Array(ProxyTierStatusSchema)),
});
export const proxyStatusMatches: Same<typeof ProxyStatusSchema.Type, T.ProxyStatus> = true;
export const PurgeReportSchema = Schema.Struct({
  blobs: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  filesTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  removedTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const purgeReportMatches: Same<typeof PurgeReportSchema.Type, T.PurgeReport> = true;
export const VerifyReportSchema = Schema.Struct({
  checks: Schema.mutable(Schema.Array(CheckSchema)),
  ok: Schema.Boolean,
});
export const verifyReportMatches: Same<typeof VerifyReportSchema.Type, T.VerifyReport> = true;
export const RebuildReportSchema = Schema.Struct({
  corruptCopy: Schema.optionalKey(Schema.NullOr(Schema.String)),
  genesisMismatch: Schema.Boolean,
  importError: Schema.optionalKey(Schema.NullOr(CoreErrorSchema)),
  keptForRecovery: Schema.mutable(Schema.Array(Schema.String)),
  missingFromFolder: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  problem: Schema.optionalKey(Schema.NullOr(Schema.String)),
  reason: Schema.String,
  rebuiltThrough: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  recordsTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  salvageComplete: Schema.Boolean,
  salvageErrors: Schema.mutable(Schema.Array(Schema.String)),
  salvaged: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  salvagedCopies: Schema.mutable(Schema.Array(Schema.String)),
  seededFromSnapshot: Schema.optionalKey(Schema.NullOr(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)))),
  verify: VerifyReportSchema,
});
export const rebuildReportMatches: Same<typeof RebuildReportSchema.Type, T.RebuildReport> = true;
export const RecordKindSchema = Schema.Literals(["edit", "undo", "redo", "merge", "cherryPick", "revert", "checkpoint", "branch", "branchSet", "drop", "present"]);
export const recordKindMatches: Same<typeof RecordKindSchema.Type, T.RecordKind> = true;
export const RecoverGroupSchema = Schema.Struct({
  branch: Schema.String,
  children: Schema.mutable(Schema.Array(Schema.String)),
  firstCommittedAt: Schema.Number.check(Schema.isInt()),
  forkGroup: Schema.optionalKey(Schema.NullOr(Schema.String)),
  forkHash: Schema.optionalKey(Schema.NullOr(Schema.String)),
  forkSeq: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  id: Schema.String,
  name: Schema.String,
  notes: Schema.mutable(Schema.Array(ConflictSchema)),
  origin: Schema.String,
  problems: Schema.mutable(Schema.Array(ConflictSchema)),
  reasons: Schema.Record(Schema.String, Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  recordsBranch: Schema.String,
  recordsTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  recoverable: Schema.Boolean,
  serverId: Schema.String,
});
export const recoverGroupMatches: Same<typeof RecoverGroupSchema.Type, T.RecoverGroup> = true;
export const SkippedFileSchema = Schema.Struct({
  path: Schema.String,
  reason: Schema.String,
});
export const skippedFileMatches: Same<typeof SkippedFileSchema.Type, T.SkippedFile> = true;
export const RecoverReportSchema = Schema.Struct({
  committed: Schema.mutable(Schema.Array(CommittedTxSchema)),
  created: Schema.mutable(Schema.Array(BranchViewSchema)),
  dismissed: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  dryRun: Schema.Boolean,
  groups: Schema.mutable(Schema.Array(RecoverGroupSchema)),
  imported: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  manual: Schema.optionalKey(Schema.NullOr(Schema.String)),
  skippedFiles: Schema.mutable(Schema.Array(SkippedFileSchema)),
});
export const recoverReportMatches: Same<typeof RecoverReportSchema.Type, T.RecoverReport> = true;
export const WarningSchema = Schema.Struct({
  code: Schema.String,
  details: Schema.Record(Schema.String, Schema.Unknown),
  message: Schema.String,
});
export const warningMatches: Same<typeof WarningSchema.Type, T.Warning> = true;
export const RefreshReportSchema = Schema.Struct({
  changed: Schema.Boolean,
  rootVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  rootsAdded: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  snapshotVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  staleDays: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535))),
  targetsVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  timestampVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  warnings: Schema.mutable(Schema.Array(WarningSchema)),
});
export const refreshReportMatches: Same<typeof RefreshReportSchema.Type, T.RefreshReport> = true;
export const RegistryProblemSchema = Schema.Struct({
  code: Schema.String,
  id: Schema.String,
  message: Schema.String,
});
export const registryProblemMatches: Same<typeof RegistryProblemSchema.Type, T.RegistryProblem> = true;
export const TrustedVersionsSchema = Schema.Struct({
  rootVersion: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  snapshotVersion: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  targetsVersion: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
  timestampVersion: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0))),
});
export const trustedVersionsMatches: Same<typeof TrustedVersionsSchema.Type, T.TrustedVersions> = true;
export const RegistryStatusSchema = Schema.Struct({
  advisoriesTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  freshness: Schema.String,
  id: Schema.String,
  kind: Schema.String,
  lastRefreshAt: Schema.optionalKey(Schema.Number.check(Schema.isInt())),
  maxStaleDays: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535)),
  path: Schema.String,
  pluginsTotal: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  rootSha256: Schema.String,
  staleDays: Schema.optionalKey(Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0), Schema.isLessThanOrEqualTo(65535))),
  trusted: TrustedVersionsSchema,
});
export const registryStatusMatches: Same<typeof RegistryStatusSchema.Type, T.RegistryStatus> = true;
export const RegistryListSchema = Schema.Struct({
  problems: Schema.mutable(Schema.Array(RegistryProblemSchema)),
  registries: Schema.mutable(Schema.Array(RegistryStatusSchema)),
});
export const registryListMatches: Same<typeof RegistryListSchema.Type, T.RegistryList> = true;
export const RenderResultSchema = Schema.Struct({
  media: Schema.optionalKey(JobMediaSchema),
  report: ExportReportSchema,
});
export const renderResultMatches: Same<typeof RenderResultSchema.Type, T.RenderResult> = true;
export const ReviewEntrySchema = Schema.Struct({
  actor: Schema.optionalKey(ActorSchema),
  author: Schema.String,
  blame: Schema.optionalKey(Schema.String),
  branch: Schema.String,
  committedAt: Schema.Number.check(Schema.isInt()),
  kind: RecordKindSchema,
  opsCount: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  origin: Schema.String,
  reason: Schema.optionalKey(Schema.String),
  seq: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  stack: Schema.optionalKey(Schema.String),
  status: EntryStatusSchema,
  txId: Schema.String,
});
export const reviewEntryMatches: Same<typeof ReviewEntrySchema.Type, T.ReviewEntry> = true;
export const ReviewHeadSchema = Schema.Struct({
  branch: Schema.String,
  branchGeneration: Schema.optionalKey(GenerationSchema),
  hash: Schema.optionalKey(Schema.String),
  seq: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const reviewHeadMatches: Same<typeof ReviewHeadSchema.Type, T.ReviewHead> = true;
export const ReviewPlanSchema = Schema.Struct({
  conflicts: Schema.mutable(Schema.Array(ConflictSchema)),
  entries: Schema.mutable(Schema.Array(ReviewEntrySchema)),
  sourceHead: ReviewHeadSchema,
  targetHead: ReviewHeadSchema,
  truncated: Schema.Boolean,
});
export const reviewPlanMatches: Same<typeof ReviewPlanSchema.Type, T.ReviewPlan> = true;
export const SavedPromptParamTypeSchema = Schema.Literals(["int", "string", "enum"]);
export const savedPromptParamTypeMatches: Same<typeof SavedPromptParamTypeSchema.Type, T.SavedPromptParamType> = true;
export const SavedPromptParamSchema = Schema.Struct({
  default: Schema.optionalKey(PromptDefaultSchema),
  max: Schema.optionalKey(Schema.Number.check(Schema.isInt())),
  min: Schema.optionalKey(Schema.Number.check(Schema.isInt())),
  name: Schema.String.check(Schema.isPattern(new RegExp("^[a-z][A-Za-z0-9]{0,31}$", "u"))),
  type: SavedPromptParamTypeSchema,
  values: Schema.optionalKey(Schema.mutable(Schema.Array(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(64))))),
});
export const savedPromptParamMatches: Same<typeof SavedPromptParamSchema.Type, T.SavedPromptParam> = true;
export const SavedPromptSchema = Schema.Struct({
  budget: Schema.optionalKey(PromptBudgetSchema),
  mode: AgentModeSchema,
  name: Schema.String.check(Schema.isPattern(new RegExp("^[a-z][a-z0-9]*(-[a-z0-9]+)*$", "u")), Schema.isMinLength(1), Schema.isMaxLength(64)),
  params: Schema.mutable(Schema.Array(SavedPromptParamSchema)),
  role: Schema.String.check(Schema.isPattern(new RegExp("^[a-z][a-z0-9]*(-[a-z0-9]+)*$", "u")), Schema.isMinLength(1), Schema.isMaxLength(64)),
  template: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(20000)),
  title: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(200)),
});
export const savedPromptMatches: Same<typeof SavedPromptSchema.Type, T.SavedPrompt> = true;
export const WaveFromSchema = Schema.Union([Schema.Literal("pcm48"), Schema.Literal("decode")], { mode: "oneOf" });
export const waveFromMatches: Same<typeof WaveFromSchema.Type, T.WaveFrom> = true;
export const WaveResultSchema = Schema.Struct({
  bytes: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  frames: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
  from: WaveFromSchema,
  key: Schema.String,
  levels: Schema.Number.check(Schema.isInt(), Schema.isGreaterThanOrEqualTo(0)),
});
export const waveResultMatches: Same<typeof WaveResultSchema.Type, T.WaveResult> = true;
export const WeightsSchema = Schema.Literals(["open", "closed", "unknown"]);
export const weightsMatches: Same<typeof WeightsSchema.Type, T.Weights> = true;
