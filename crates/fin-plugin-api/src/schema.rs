//! The types `@finisher/core-types` generates from this crate, registered by
//! `crates/fin-store/examples/export_schema.rs`.

use schemars::SchemaGenerator;

use crate::contribution::{ContributionKind, Stability};
use crate::customise;
use crate::licence::LicenceClass;
use crate::manifest::ui::{Keybinding, Keymap, MenuEntry};
use crate::manifest::{
    AnalyzerContribution, CommandAudience, CommandContribution, CommandInput,
    FileCommandContribution, FileDirection, HookContribution, Manifest, ModelFile,
    SlotContribution, SlotOn, UiContributions, UiOverlays, UiSurfaces,
};
use crate::permission::{Permission, PermissionDiff};
use crate::protocol::{self, calls, calls_analysis};
use crate::risk::Risk;
use crate::schema_subset::{ArgProblem, SchemaError, SchemaSubset};
use crate::validate::Invalid;

pub fn register_schemas(g: &mut SchemaGenerator) {
    // 8J Task 7: the role and saved-prompt definitions (`definitions`).
    g.subschema_for::<crate::definitions::RoleDefinition>();
    g.subschema_for::<crate::definitions::SavedPrompt>();
    // 8J Task 11: a pack's skill (`definitions::skill`).
    g.subschema_for::<crate::definitions::Skill>();
    g.subschema_for::<Manifest>();
    g.subschema_for::<Permission>();
    g.subschema_for::<PermissionDiff>();
    g.subschema_for::<Risk>();
    g.subschema_for::<LicenceClass>();
    g.subschema_for::<ContributionKind>();
    g.subschema_for::<Invalid>();
    // 8B: contributions, the argument schema subset and the protocol.
    g.subschema_for::<CommandContribution>();
    g.subschema_for::<HookContribution>();
    g.subschema_for::<SchemaSubset>();
    g.subschema_for::<SchemaError>();
    g.subschema_for::<ArgProblem>();
    g.subschema_for::<protocol::PluginContext>();
    g.subschema_for::<protocol::PluginRefFull>();
    g.subschema_for::<protocol::HandleInfo>();
    g.subschema_for::<protocol::FileRef>();
    g.subschema_for::<protocol::RuntimeInfo>();
    g.subschema_for::<protocol::CallLimits>();
    g.subschema_for::<protocol::CommandRun>();
    g.subschema_for::<protocol::CommandOut>();
    g.subschema_for::<protocol::PluginError>();
    g.subschema_for::<protocol::PluginCommandInfo>();
    g.subschema_for::<protocol::PluginCommandList>();
    g.subschema_for::<protocol::PluginCommandRunRequest>();
    g.subschema_for::<protocol::CommandOutcome>();
    g.subschema_for::<protocol::PluginCommandRunResult>();
    // 8K Task 8: the `plugin.ui` v1 params and answer, and `plugin.ui.render`.
    g.subschema_for::<protocol::UiRender>();
    g.subschema_for::<protocol::UiRenderOut>();
    g.subschema_for::<protocol::PluginUiRenderRequest>();
    g.subschema_for::<protocol::PluginUiRenderResult>();
    // 8K Task 9: the UI host calls, `plugin.ui.reveal` and `plugin.ui.subscribe`'s items.
    g.subschema_for::<protocol::UiStateSet>();
    g.subschema_for::<protocol::UiNotify>();
    g.subschema_for::<protocol::UiReveal>();
    g.subschema_for::<protocol::RevealArg>();
    g.subschema_for::<protocol::PluginUiRevealRequest>();
    g.subschema_for::<protocol::PluginUiSubscribeRequest>();
    g.subschema_for::<protocol::RevealMode>();
    g.subschema_for::<protocol::UiOrigin>();
    g.subschema_for::<protocol::PluginUiStreamItem>();
    // 8K Task 10: surface writes, their confirmation and the surfaces-edit records.
    g.subschema_for::<protocol::ClientContext>();
    g.subschema_for::<protocol::UiActionRef>();
    g.subschema_for::<protocol::PluginUiActRequest>();
    g.subschema_for::<protocol::PluginUiConfirmRequest>();
    g.subschema_for::<protocol::PluginUiActionsRequest>();
    g.subschema_for::<protocol::PluginUiActions>();
    g.subschema_for::<protocol::PluginUiCardRequest>();
    g.subschema_for::<protocol::PluginUiCard>();
    g.subschema_for::<protocol::PluginUiEditSetRequest>();
    g.subschema_for::<protocol::PluginUiEditListRequest>();
    g.subschema_for::<protocol::PluginUiEditList>();
    // 8L Task 7: the file commands' client RPCs.
    g.subschema_for::<protocol::PluginFileInfo>();
    g.subschema_for::<protocol::PluginFileList>();
    g.subschema_for::<protocol::PluginFileImported>();
    g.subschema_for::<protocol::PluginFileRunRequest>();
    g.subschema_for::<protocol::PluginFileRunResult>();
    g.subschema_for::<protocol::JobRights>();
    g.subschema_for::<protocol::PluginScope>();
    g.subschema_for::<protocol::Reach>();
    g.subschema_for::<protocol::RightsBranch>();
    g.subschema_for::<protocol::RightsPrincipal>();
    g.subschema_for::<calls::HostMethod>();
    g.subschema_for::<calls::ProjectSnapshot>();
    g.subschema_for::<calls::ProjectSnapshotPage>();
    g.subschema_for::<calls::ProjectView>();
    g.subschema_for::<calls::ProjectViewText>();
    g.subschema_for::<calls::HttpMethod>();
    g.subschema_for::<calls::Header>();
    g.subschema_for::<calls::HttpRequest>();
    g.subschema_for::<calls::NetFetch>();
    g.subschema_for::<calls::NetFetchReply>();
    g.subschema_for::<calls::NetRead>();
    g.subschema_for::<calls::NetReadPage>();
    g.subschema_for::<calls::LogLevel>();
    g.subschema_for::<calls::Log>();
    // 7F: the hook protocol.
    g.subschema_for::<protocol::HookEvent>();
    g.subschema_for::<protocol::HookSession>();
    g.subschema_for::<protocol::HookProject>();
    g.subschema_for::<protocol::HookRequest>();
    g.subschema_for::<protocol::PluginHookProject>();
    g.subschema_for::<protocol::PluginHookRequest>();
    g.subschema_for::<protocol::HookReply>();
    g.subschema_for::<protocol::HookRun>();
    // 8C: analyzers, models, the `analyze` kind and the analysis host calls.
    g.subschema_for::<AnalyzerContribution>();
    g.subschema_for::<ModelFile>();
    g.subschema_for::<protocol::AnalyzeRun>();
    g.subschema_for::<protocol::AnalyzeResult>();
    g.subschema_for::<calls_analysis::MsRange>();
    g.subschema_for::<calls_analysis::MediaPcm>();
    g.subschema_for::<calls_analysis::MediaPcmReply>();
    g.subschema_for::<calls_analysis::Delivery>();
    g.subschema_for::<calls_analysis::AnalysisGet>();
    g.subschema_for::<calls_analysis::AnalysisGetReply>();
    g.subschema_for::<calls_analysis::AnalysisFind>();
    g.subschema_for::<calls_analysis::AnalysisFindReply>();
    g.subschema_for::<calls_analysis::JobSubmit>();
    g.subschema_for::<calls_analysis::JobSubmitReply>();
    g.subschema_for::<crate::ModelState>();
    g.subschema_for::<crate::ModelEvent>();
    g.subschema_for::<crate::ModelChoiceEvent>();
    g.subschema_for::<crate::ModelInfo>();
    // 8L Task 1: file commands.
    g.subschema_for::<FileCommandContribution>();
    g.subschema_for::<FileDirection>();
    // 8H Task 11: slots.
    g.subschema_for::<SlotContribution>();
    g.subschema_for::<SlotOn>();
    // 8L Task 2: the `plugin.file` v1 params and answer.
    g.subschema_for::<protocol::FileInput>();
    g.subschema_for::<protocol::FileSnapshot>();
    g.subschema_for::<protocol::FileRun>();
    g.subschema_for::<protocol::FileTx>();
    g.subschema_for::<protocol::FileOutput>();
    g.subschema_for::<protocol::FileReceipt>();
    g.subschema_for::<protocol::FileResult>();
    // 8L Task 6: an export's answer, as placed.
    g.subschema_for::<protocol::FileExported>();
    g.subschema_for::<protocol::FilePlaced>();
    g.subschema_for::<protocol::FilePlacedAt>();
    // 8I Task 1: the kernel key table and the alias kinds (the table's rows ride in the export's
    // root `x-customise`, fin-store's `export_schema`).
    g.subschema_for::<customise::CustomiseExport>();
    g.subschema_for::<customise::KernelKey>();
    g.subschema_for::<customise::KeyValueType>();
    g.subschema_for::<customise::InlineKind>();
    g.subschema_for::<customise::KeyDefault>();
    g.subschema_for::<customise::KeyParam>();
    g.subschema_for::<customise::PrecedenceClass>();
    g.subschema_for::<customise::AliasKind>();
    g.subschema_for::<customise::AliasKindRow>();
    g.subschema_for::<customise::CapabilityPattern>();
    g.subschema_for::<customise::Modality>();
    // 8I Task 2: the customisation contributions, the layer document and the project file. The
    // contributions are not in `Manifest`'s schema until a host consumes them (Tasks 12–14).
    g.subschema_for::<crate::manifest::SettingContribution>();
    g.subschema_for::<crate::manifest::ProfileContribution>();
    g.subschema_for::<crate::manifest::SuggestionContribution>();
    g.subschema_for::<customise::CustomiseDoc>();
    g.subschema_for::<customise::ProjectCustomise>();
    // 8K Task 1: the stability marks and `contributes.ui` by surface (not yet in `Contributes`'
    // schema, which lists the kinds this host consumes).
    g.subschema_for::<Stability>();
    g.subschema_for::<UiContributions>();
    g.subschema_for::<UiSurfaces>();
    g.subschema_for::<UiOverlays>();
    // 8K Task 2: the closed UI tables (the schema export's `x-ui`) and the expression form.
    g.subschema_for::<crate::manifest::ui::tables::UiTables>();
    // 8K Task 16: the panel tables (the schema export's `x-panel`).
    g.subschema_for::<crate::panel::PanelTables>();
    g.subschema_for::<crate::manifest::ui::expr::ExprOp>();
    g.subschema_for::<crate::manifest::ui::expr::ExprProblem>();
    // 8K Task 4: theme tokens, locked tokens, dock zones, density sizes, layouts, contrast lint.
    g.subschema_for::<crate::manifest::ui::themes::ThemeBase>();
    g.subschema_for::<crate::manifest::ui::themes::ThemeContribution>();
    g.subschema_for::<crate::manifest::ui::themes::ThemeFallbackReason>();
    g.subschema_for::<crate::manifest::ui::tokens::TokenCategory>();
    g.subschema_for::<crate::manifest::ui::tokens::TokenKind>();
    g.subschema_for::<crate::manifest::ui::tokens::LockedCategory>();
    g.subschema_for::<crate::manifest::ui::tokens::TokenRole>();
    g.subschema_for::<crate::manifest::ui::tokens::LockedToken>();
    g.subschema_for::<crate::manifest::ui::tokens::TokenValue>();
    g.subschema_for::<crate::manifest::ui::zones::DockZone>();
    g.subschema_for::<crate::manifest::ui::zones::DensitySize>();
    g.subschema_for::<crate::manifest::ui::zones::DockAssignment>();
    g.subschema_for::<crate::manifest::ui::zones::LayoutContribution>();
    g.subschema_for::<crate::manifest::ui::zones::LayoutFallbackReason>();
    g.subschema_for::<crate::manifest::ui::selection::UiSelectionRequest>();
    g.subschema_for::<crate::manifest::ui::selection::UiSelection>();
    g.subschema_for::<crate::manifest::ui::served::PluginUiContributions>();
    g.subschema_for::<crate::validate::ui::contrast::ContrastIssue>();
    g.subschema_for::<crate::validate::ui::contrast::LowContrastWarning>();
    // 8K Task 5: command placement/audience enums and menus, keybindings, keymaps.
    g.subschema_for::<CommandAudience>();
    g.subschema_for::<CommandInput>();
    g.subschema_for::<MenuEntry>();
    g.subschema_for::<Keybinding>();
    g.subschema_for::<Keymap>();
    // 8H Task 2: the pack shader and LUT entries (typed, not consumed until 8H Tasks 22–25, so
    // not yet in `Contributes`' schema).
    g.subschema_for::<crate::manifest::media::EffectContribution>();
    g.subschema_for::<crate::manifest::media::TransitionContribution>();
    g.subschema_for::<crate::manifest::media::GeneratorContribution>();
    g.subschema_for::<crate::manifest::media::LutContribution>();
    // 8H Task 4: the `view` budget as a type (`ViewPassesPerWindow = 8`), for sub-project 9's
    // drawer and 8K's console, and the budget rule's shapes.
    g.subschema_for::<crate::stage_abi::view::ViewPassesPerWindow>();
    g.subschema_for::<crate::stage_abi::view::ViewSource>();
    g.subschema_for::<crate::stage_abi::view::ViewPane>();
    g.subschema_for::<crate::stage_abi::view::ViewBudget>();
    // 8K Task 6: editors, cards and panels (panels typed, still unconsumed).
    g.subschema_for::<crate::manifest::ui::Editor>();
    g.subschema_for::<crate::manifest::ui::Card>();
    g.subschema_for::<crate::manifest::ui::Panel>();
    // 8L Task 11–12: workflows contribution, closed expression form, and command outputs.
    g.subschema_for::<crate::workflow::OutputIdKind>();
    g.subschema_for::<crate::manifest::CommandOutput>();
    g.subschema_for::<crate::workflow::expr::WorkflowExprOp>();
    g.subschema_for::<crate::workflow::expr::WorkflowExpr>();
    g.subschema_for::<crate::workflow::expr::WorkflowExprProblem>();
    g.subschema_for::<crate::manifest::WorkflowFailPolicy>();
    g.subschema_for::<crate::manifest::WorkflowStepOn>();
    g.subschema_for::<crate::manifest::WorkflowStep>();
    g.subschema_for::<crate::manifest::WorkflowTriggerBase>();
    g.subschema_for::<crate::manifest::WorkflowTrigger>();
    g.subschema_for::<crate::manifest::WorkflowContribution>();
}
