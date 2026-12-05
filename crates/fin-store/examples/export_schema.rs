//! Prints the JSON Schema of the TypeScript contract to stdout: `fin-core`'s types plus the
//! envelope types the engine sends (and `Tx.via`'s `Via`, by name) that live above it (fin-store's
//! [`Generation`], [`EngineEvent`], [`TxSetAside`], [`CommitAnswer`] (`tx.commit`'s, #617),
//! [`HistoryResult`], [`MergeReport`],
//! [`HistoryLog`], [`DropReq`] (the one history request whose shape the contracts take from here, plan 5E),
//! [`DropManyReq`] and [`DropManyReport`] (finisherd's review drops in one transaction, #375),
//! [`ReviewPlan`] (with fin-core's `ReviewEntry`, plan 5E Decision 7), [`RecoverReport`],
//! the status fin-node serves ([`ProjectStatusView`]: [`ProjectStatus`] and the font summary),
//! the [`VerifyReport`], [`RebuildReport`] and [`CompactReport`] of the long calls,
//! and the [`WriteGuard`] finisherd sends with every write;
//! fin-probe's [`Probe`]; fin-fonts' [`FontCatalog`], [`FileState`], [`FontsStatus`],
//! [`FontsPlan`]). `FramePlan`, `AudioPlan` (with its items' `AudioEffectPlan` and
//! `ParamSegment`, plan 6C Decision 15), `TextLayout`, `ParamSpec` and `EffectDomain` (an
//! effect kind's domain, plan 6C Decision 13) come from fin-core, as do the schema 7 model
//! enums `Fit`, `FrameBlend` and `CaptionAnimation` (plan 6D Tasks 4 and 4b, named even where a
//! field inlines them), and
//! so do the diagnostics event types (`events::Envelope`, `AnyPayload`, the kind-keyed
//! `EventPayload` and every payload type, by `events::kinds::register_schemas`), and the
//! journal's (`fin-journal`: `PrivacySettings`, `ConsentState`, `JournalStatus`, `Filter`,
//! `PurgeSelector`, `PurgeReport`, `ProjectPolicy`, `DiagnosticsReport`, `ExportPage`;
//! `CollectPolicy` is fin-core's), the media types of `fin-media` (`MediaInfo` and its
//! parts; the media job params, inputs and results of `fin_media::jobs`, sub-project 6),
//! the job envelope of `fin-jobs` with the test kinds' params and
//! results (`JobDone` and `WorkerExit` are fin-core payloads, registered with the others),
//! the JSON shapes of fin-node's `JobHost` (`fin-jobhost`'s `wire`),
//! the plugin model's (`fin-plugin-api`: the role and saved-prompt definitions (`RoleDefinition`,
//! `SavedPrompt`, 8J Task 7), `Manifest`, `Permission`, `PermissionDiff`, `Risk`,
//! `LicenceClass`, `ContributionKind` and its `Stability`, `Invalid`, the `commands` and `hooks`
//! contributions, `contributes.ui` by surface (`UiContributions`, plan 8K),
//! the argument schema subset's `SchemaSubset`, `SchemaError` and `ArgProblem`, and the plugin
//! protocol's context, command, call, rights and error types, by `schema::register_schemas`) and its
//! store's (`fin-registry`: `InstallPlan`, `InstalledPlugin`, `Accept`, `ValidationReport`,
//! `TargetCustom`), the sandbox profiles' typed inputs (`fin-sandbox`: `AgentInput`,
//! `HookInput`, `WorkerInput`, `PluginInput`, `SandboxProfile`; sub-project 7C), and
//! the library indexer's wire types of `fin-library` (`RawRel`, `Expect`, `ScanEntry`,
//! `DirDone`, `ScanBatch`, `KnownDir`, `VolumeIdentity`, `RootState`, `Placeholder`, the
//! `library` family's params, results and calls; sub-project 5D), and fin-core's analysis
//! types (`analysis::register_schemas`: `ArtifactRef`, the recipe, the transcript, marks, word ranges and their echo; 8C), and the pending queue's wire shapes of `fin-wasm` (`PendingEvent`, `PendingRow`, `PendingSendForm`, `PendingProposed`; arch D50, #321) with its session's reads for a client store (`SessionChanges`, `SessionEntities`; sub-project 9).
//! The root also carries the kernel key table of `fin-plugin-api`'s `customise` as `x-customise`
//! (8I Task 1), which the `customise-keys` mirror emitter reads, and its closed UI tables as `x-ui`
//! (8K Task 2), which the `ui-tables` mirror emitter reads, and the panel tables as `x-panel` (8K
//! Task 16), which the `panel-tables` mirror emitter reads.
//! `@finisher/core-types` is generated from it (`packages/core-types/scripts/generate.mjs`).
//! Here, not in `fin-core`, because `fin-core` cannot depend on the crates above it.

use fin_fonts::{FileState, FontCatalog, FontsPlan, FontsStatus};
use fin_probe::Probe;
use fin_store::{
    BranchCreated, BranchView, CommitAnswer, CompactReport, DropManyReport, DropManyReq, DropReq,
    EngineEvent, Generation, HistoryLog, HistoryResult, MergeReport, ProjectStatus,
    ProjectStatusView, RebuildReport, RecoverGroup, RecoverReport, ReviewPlan, SkippedFile,
    TxSetAside, VerifyReport, WriteGuard,
};

fn main() {
    let schema = fin_core::json_schema_with(|g| {
        g.subschema_for::<fin_core::Link>();
        // Reached through `Tx.via` too; named so the plugin SDKs can import it (plan 8B Task 3).
        g.subschema_for::<fin_core::tx::Via>();
        g.subschema_for::<fin_core::Conflict>();
        g.subschema_for::<Generation>();
        g.subschema_for::<fin_core::branch::BranchState>();
        g.subschema_for::<BranchView>();
        g.subschema_for::<BranchCreated>();
        g.subschema_for::<CommitAnswer>();
        g.subschema_for::<HistoryResult>();
        g.subschema_for::<MergeReport>();
        g.subschema_for::<HistoryLog>();
        g.subschema_for::<DropReq>();
        g.subschema_for::<DropManyReq>();
        g.subschema_for::<DropManyReport>();
        g.subschema_for::<ReviewPlan>();
        g.subschema_for::<RecoverGroup>();
        g.subschema_for::<SkippedFile>();
        g.subschema_for::<RecoverReport>();
        g.subschema_for::<fin_core::history::Stacks>();
        g.subschema_for::<EngineEvent>();
        g.subschema_for::<TxSetAside>();
        g.subschema_for::<WriteGuard>();
        g.subschema_for::<ProjectStatus>();
        g.subschema_for::<ProjectStatusView>();
        g.subschema_for::<VerifyReport>();
        g.subschema_for::<RebuildReport>();
        g.subschema_for::<CompactReport>();
        g.subschema_for::<Probe>();
        g.subschema_for::<fin_core::TextLayout>();
        // Arch D50 (#321): the pending queue's wire shapes, which `@finisher/preview`'s queue reads.
        g.subschema_for::<fin_wasm::core::pending::Event>();
        g.subschema_for::<fin_wasm::core::pending::Row>();
        g.subschema_for::<fin_wasm::core::pending::SendForm>();
        g.subschema_for::<fin_wasm::core::pending::Proposed>();
        // Sub-project 9 Task 6: the session's reads for a client store.
        g.subschema_for::<fin_wasm::core::changes::Changes>();
        g.subschema_for::<fin_wasm::core::changes::Entities>();
        g.subschema_for::<fin_wasm::core::changes::IdsToRead>();
        g.subschema_for::<fin_core::params::EffectDomain>();
        g.subschema_for::<fin_core::Fit>();
        g.subschema_for::<fin_core::FrameBlend>();
        g.subschema_for::<fin_core::CaptionAnimation>();
        fin_core::analysis::register_schemas(g);
        g.subschema_for::<fin_core::eval::AudioEffectPlan>();
        g.subschema_for::<fin_core::eval::ParamSegment>();
        g.subschema_for::<FontCatalog>();
        g.subschema_for::<FileState>();
        g.subschema_for::<FontsStatus>();
        g.subschema_for::<FontsPlan>();
        g.subschema_for::<fin_core::events::Envelope>();
        g.subschema_for::<fin_core::events::AnyPayload>();
        g.subschema_for::<fin_core::events::EventPayload>();
        fin_core::events::kinds::register_schemas(g);
        // The journal writer's closed lists (#322, #618): stored payloads read them as a `StoredName`;
        // contracts' `Weights` and `ApprovalKind` are these.
        g.subschema_for::<fin_core::events::payloads::SessionTrigger>();
        g.subschema_for::<fin_core::events::payloads::Weights>();
        g.subschema_for::<fin_core::events::payloads::ApprovalKind>();
        g.subschema_for::<fin_core::events::CollectPolicy>();
        g.subschema_for::<fin_journal::PrivacySettings>();
        g.subschema_for::<fin_journal::ConsentState>();
        g.subschema_for::<fin_journal::JournalStatus>();
        g.subschema_for::<fin_journal::Filter>();
        g.subschema_for::<fin_journal::PurgeSelector>();
        g.subschema_for::<fin_journal::PurgeReport>();
        g.subschema_for::<fin_journal::ProjectPolicy>();
        g.subschema_for::<fin_journal::DiagnosticsReport>();
        g.subschema_for::<fin_journal::ExportPage>();
        g.subschema_for::<fin_media::MediaInfo>();
        // Every media job kind's params, result and files (`fin_media::jobs::kinds`, #230).
        fin_media::jobs::kinds::schema_roots(g);
        // What a media job must not open (`start.job.extra.avoid`, 6B-1 Task 8 review round 2).
        g.subschema_for::<fin_media::jobs::BackendAvoid>();
        g.subschema_for::<fin_media::jobs::JobSnapshot>();
        g.subschema_for::<fin_media::jobs::RenderManifest>();
        // A media job's inputs by name and their binding (#327).
        g.subschema_for::<fin_media::jobs::JobInputs>();
        g.subschema_for::<fin_media::jobs::InputBinding>();
        g.subschema_for::<fin_media::jobs::PcmRef>();
        // The media cache (6B-1 Task 13): `meta.json`, the key input, `media.cache.status|gc`.
        g.subschema_for::<fin_media::cache::EntryMeta>();
        g.subschema_for::<fin_media::cache::KeyInput>();
        g.subschema_for::<fin_media::cache::CacheStatus>();
        g.subschema_for::<fin_media::cache::CacheGcResult>();
        // The audio backend table (6C Task 12).
        g.subschema_for::<fin_media::backend_audio::AudioBackendEntry>();
        // Format templates as data (6E Task 2): first-party and, from Task 2b, content packs.
        g.subschema_for::<fin_media::export::FormatTemplate>();
        // An export's pre-submit facts (6E Task 7a: `renderFacts`, with fin-core's `RangeRefs`).
        g.subschema_for::<fin_media::export::facts::RenderFacts>();
        // The export preflight (6E Task 8a): its facts and its report.
        g.subschema_for::<fin_media::export::preflight::PreflightFacts>();
        g.subschema_for::<fin_media::export::preflight::PreflightReport>();
        // The size class each template of an export is checked at (6E Task 19).
        g.subschema_for::<fin_media::export::template_sides::TemplateSide>();
        g.subschema_for::<fin_library::RawRel>();
        g.subschema_for::<fin_library::Expect>();
        g.subschema_for::<fin_library::ScanEntry>();
        g.subschema_for::<fin_library::DirDone>();
        g.subschema_for::<fin_library::ScanBatch>();
        g.subschema_for::<fin_library::KnownDir>();
        g.subschema_for::<fin_library::VolumeIdentity>();
        g.subschema_for::<fin_library::RootState>();
        g.subschema_for::<fin_library::Placeholder>();
        fin_library::params::register_schemas(g);
        fin_jobs::register_schemas(g);
        fin_jobs::test_kinds::register_schemas(g);
        fin_jobhost::wire::register_schemas(g);
        fin_plugin_api::schema::register_schemas(g);
        fin_registry::schema::register_schemas(g);
        fin_sandbox::register_schemas(g);
    });
    let mut schema = schema;
    // 8I Task 1: the kernel key table and the alias kinds as data, beside `x-schemaVersion`;
    // `scripts/registries/customise-keys.mjs` mirrors it into the contracts and the docs.
    schema["x-customise"] =
        serde_json::to_value(fin_plugin_api::customise::export()).expect("the table serializes");
    // 8K Task 2: the closed UI tables (vocabulary, host-context paths, live sources, the
    // expression form); `scripts/registries/ui-tables.mjs` mirrors them into the contracts.
    schema["x-ui"] = serde_json::to_value(fin_plugin_api::manifest::ui::tables::export())
        .expect("the tables serialize");
    // 8K Task 16: the panel tables (headers, the partition and host-session request filters and
    // their golden cases, the resolver rules); `scripts/registries/panel-tables.mjs` mirrors them.
    schema["x-panel"] =
        serde_json::to_value(fin_plugin_api::panel::export()).expect("the tables serialize");
    println!(
        "{}",
        serde_json::to_string_pretty(&schema).expect("schema serializes")
    );
}
