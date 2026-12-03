// A payload every RPC's schema accepts (it need not name anything that exists), one file per
// feature (the tag's first segment) under payloads/. Each file's mapped type makes a new RPC without
// a sample a type error there, and this one's makes a missing feature one, so tests that walk every
// RPC cover it.
import { AGENT_PAYLOADS } from "./payloads/agent.ts";
import { ANALYSIS_PAYLOADS } from "./payloads/analysis.ts";
import { ASSET_PAYLOADS } from "./payloads/asset.ts";
import { AUTH_PAYLOADS } from "./payloads/auth.ts";
import { BRANCH_PAYLOADS } from "./payloads/branch.ts";
import { CONSOLE_PAYLOADS } from "./payloads/console.ts";
import { CUSTOMISE_PAYLOADS } from "./payloads/customise.ts";
import { DIAGNOSTICS_PAYLOADS } from "./payloads/diagnostics.ts";
import { ENV_PAYLOADS } from "./payloads/env.ts";
import { EVAL_PAYLOADS } from "./payloads/eval.ts";
import { FONTS_PAYLOADS } from "./payloads/fonts.ts";
import { HISTORY_PAYLOADS } from "./payloads/history.ts";
import { INGEST_PAYLOADS } from "./payloads/ingest.ts";
import { JOBS_PAYLOADS } from "./payloads/jobs.ts";
import { LIBRARY_PAYLOADS } from "./payloads/library.ts";
import { MEDIA_PAYLOADS } from "./payloads/media.ts";
import { MODELS_PAYLOADS } from "./payloads/models.ts";
import { OPS_PAYLOADS } from "./payloads/ops.ts";
import { PATCHES_PAYLOADS } from "./payloads/patches.ts";
import { PLUGIN_PAYLOADS } from "./payloads/plugin.ts";
import { PRESENCE_PAYLOADS } from "./payloads/presence.ts";
import { PROJECT_PAYLOADS } from "./payloads/project.ts";
import { REGISTRY_PAYLOADS } from "./payloads/registry.ts";
import { REVIEW_PAYLOADS } from "./payloads/review.ts";
import { SERVER_PAYLOADS } from "./payloads/server.ts";
import { SETTINGS_PAYLOADS } from "./payloads/settings.ts";
import { SNAPSHOT_PAYLOADS } from "./payloads/snapshot.ts";
import { TRAINING_PAYLOADS } from "./payloads/training.ts";
import { TX_PAYLOADS } from "./payloads/tx.ts";
import { WORKSPACE_PAYLOADS } from "./payloads/workspace.ts";
import type { FinRpcTag } from "./payloads/shared.ts";

export { type FinRpcTag, P } from "./payloads/shared.ts";

export const SAMPLE_PAYLOADS: { readonly [T in FinRpcTag]: Record<string, unknown> } = {
  ...AGENT_PAYLOADS,
  ...ANALYSIS_PAYLOADS,
  ...ASSET_PAYLOADS,
  ...AUTH_PAYLOADS,
  ...BRANCH_PAYLOADS,
  ...CONSOLE_PAYLOADS,
  ...CUSTOMISE_PAYLOADS,
  ...DIAGNOSTICS_PAYLOADS,
  ...ENV_PAYLOADS,
  ...EVAL_PAYLOADS,
  ...FONTS_PAYLOADS,
  ...HISTORY_PAYLOADS,
  ...INGEST_PAYLOADS,
  ...JOBS_PAYLOADS,
  ...LIBRARY_PAYLOADS,
  ...MEDIA_PAYLOADS,
  ...MODELS_PAYLOADS,
  ...OPS_PAYLOADS,
  ...PATCHES_PAYLOADS,
  ...PLUGIN_PAYLOADS,
  ...PRESENCE_PAYLOADS,
  ...PROJECT_PAYLOADS,
  ...REGISTRY_PAYLOADS,
  ...REVIEW_PAYLOADS,
  ...SERVER_PAYLOADS,
  ...SETTINGS_PAYLOADS,
  ...SNAPSHOT_PAYLOADS,
  ...TRAINING_PAYLOADS,
  ...TX_PAYLOADS,
  ...WORKSPACE_PAYLOADS,
};
