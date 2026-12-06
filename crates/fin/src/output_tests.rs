//! `output.rs`'s unit tests (kept apart so the module stays under the size limit).
use super::*;

/// Every row of the catalogue exits with its class's code (#323 Task 2: `exit_code` reads it).
#[test]
fn exit_code_is_the_catalogue_class() {
    for e in fin_errors::entries() {
        assert_eq!(exit_code(e.code, None), e.class.exit(), "{}", e.code);
    }
    assert_eq!(exit_code("NO_SUCH_CODE_EVER", None), Class::Internal.exit());
}

/// 7G Task 1 reserves two validation codes (exit 3); their rows are in `fin-errors`.
#[test]
fn reserved_7g_codes_exit_3() {
    assert_eq!(exit_code("ASSET_UPDATE_INVALID", None), 3);
    assert_eq!(exit_code("GUIDE_TOPIC_UNKNOWN", None), 3);
}

/// Arch-schema9 Task 7: a library id taken, a root not mapped here.
#[test]
fn root_codes_exit_3() {
    assert_eq!(exit_code("LIBRARY_ID_TAKEN", None), 3);
    assert_eq!(exit_code("ASSET_ROOT_UNMAPPED", None), 3);
    assert_eq!(exit_code("ASSET_HASH_MISSING", None), 3);
}

#[test]
fn exit_codes_follow_the_contract() {
    assert_eq!(exit_code("USAGE", None), 2);
    assert_eq!(exit_code("APPROVAL_PENDING", None), 8);
    assert_eq!(exit_code("APPROVAL_DENIED", None), 7);
    assert_eq!(exit_code("ROLE_UNKNOWN", None), 3);
    assert_eq!(exit_code("PROVIDER_AUTH", None), 5);
    assert_eq!(exit_code("TOOL_TIMEOUT", None), 5);
    assert_eq!(exit_code("AGENT_ARGS", None), 2);
    assert_eq!(exit_code("TICKET_LIMIT", None), 5);
    assert_eq!(exit_code("CREDENTIAL_LIMIT", None), 4);
    assert_eq!(exit_code("APPROVAL_LIMIT", None), 4);
    assert_eq!(exit_code("APPROVAL_REQUIRED", None), 7);
    assert_eq!(exit_code("CREDENTIAL_REVOKED", None), 7);
    assert_eq!(exit_code("CREDENTIAL_EXPIRED", None), 7);
    assert_eq!(exit_code("BRANCH_IN_USE", None), 4);
    assert_eq!(exit_code("BRANCH_NOT_ALLOWED", None), 7);
    assert_eq!(exit_code("TX_TOO_LARGE", None), 2);
    assert_eq!(exit_code("CONFLICT", None), 4);
    assert_eq!(exit_code("NEIGHBOURS_GONE", None), 4);
    assert_eq!(exit_code("SEGMENT_COLLISION", None), 4);
    assert_eq!(exit_code("RECORD_TOO_LARGE", None), 3);
    assert_eq!(exit_code("BASE_REV_AHEAD", None), 4);
    assert_eq!(exit_code("PROJECT_READ_ONLY", None), 4);
    assert_eq!(exit_code("LEASE_TAKEOVER_REFUSED", None), 4);
    assert_eq!(exit_code("LEASE_LOST", None), 4);
    assert_eq!(exit_code("HISTORY_REWOUND", None), 4);
    assert_eq!(exit_code("TX_SET_ASIDE", None), 4);
    assert_eq!(exit_code("UNSUPPORTED_HASH", None), 3);
    for code in [
        "UNSUPPORTED_CONTAINER",
        "UNSUPPORTED_TRANSFORM",
        "MEDIA_CORRUPT",
        "MEDIA_LIMIT",
        "EXPORT_DESTINATION",
    ] {
        assert_eq!(exit_code(code, None), 3, "{code}");
    }
    assert_eq!(exit_code("VERIFY_FAILED", None), 3);
    assert_eq!(exit_code("DB_IN_USE", None), 5);
    assert_eq!(exit_code("REBUILD_DEFERRED", None), 5);
    assert_eq!(exit_code("CONTROL_DB_BUSY", None), 5);
    assert_eq!(exit_code("CONSENT_UI_ONLY", None), 2);
    assert_eq!(exit_code("JOURNAL_UNAVAILABLE", None), 5);
    assert_eq!(exit_code("SETTINGS_INVALID", None), 5);
    assert_eq!(exit_code("SETTINGS_WRITE_FAILED", None), 5);
    assert_eq!(exit_code("EVENT_KIND_UNKNOWN", None), 3);
    assert_eq!(exit_code("EVENT_INVALID", None), 3);
    assert_eq!(exit_code("EVENT_TOO_LARGE", None), 3);
    assert_eq!(exit_code("FONT_FETCH_FAILED", None), 5);
    for code in [
        "GPU_UNAVAILABLE",
        "GPU_DEVICE_LOST",
        "GPU_OUT_OF_MEMORY",
        "ENCODER_HUNG",
        // 6B-2 Decision 9: a hardware decoder hung twice, or with no fallback left.
        "DECODER_HUNG",
        "CACHE_IO",
        // 6B-1 (plan Task 19): the proxy a consumer needs is being made; 7C's sandbox code.
        "PROXY_UNAVAILABLE",
        "SANDBOX_UNAVAILABLE",
        // 6D Task 17: `media.matte.encode` on a server with no matte producer.
        "MATTE_PRODUCER_UNAVAILABLE",
        // audit-p review S3: no container-parse permit freed in time.
        "MEDIA_BUSY",
    ] {
        assert_eq!(exit_code(code, None), 5, "{code}");
    }
    // An original's content changed under a request (6B-1).
    assert_eq!(exit_code("ASSET_CHANGED", None), 3);
    // 6E Task 14: the export's refusals (validation) and what the machine could not do.
    for code in [
        "ORIGINALS_MISSING",
        "CAPTIONS_UNMEASURED",
        "MATTE_MISSING",
        "LUT_INVALID",
        "TEMPLATE_INVALID",
        "LAYER_UNAVAILABLE",
        "REV_UNAVAILABLE",
        "FORMAT_TEMPLATE_INVALID",
        "AUDIO_EFFECT_UNAVAILABLE",
    ] {
        assert_eq!(exit_code(code, None), 3, "{code}");
    }
    for code in [
        "EXPORT_TEMPLATE_UNSUPPORTED",
        "ENCODE_FAILED",
        "CODEC_UNAVAILABLE",
        // 6D Task 24: a template check that could not run (retryable).
        "TEMPLATE_UNCHECKED",
    ] {
        assert_eq!(exit_code(code, None), 5, "{code}");
    }
    assert_eq!(exit_code("FONTS_DAMAGED", None), 5);
    assert_eq!(exit_code("SHM_REFUSED", None), 5);
    // Registries (8A Task 9a, spec §13): 3 for what is not there or malformed, 4 for a
    // clash, 5 for unreachable or a suspect clock, 7 when a person must look.
    for (code, exit) in [
        ("REGISTRY_NOT_FOUND", 3),
        ("REGISTRY_INVALID", 3),
        ("PLUGIN_NOT_FOUND", 3),
        ("REGISTRY_EXISTS", 4),
        ("REGISTRY_UNREACHABLE", 5),
        ("CLOCK_SUSPECT", 5),
        ("REGISTRY_UNTRUSTED", 7),
        ("TUF_SIGNATURE", 7),
        ("TUF_THRESHOLD", 7),
        ("TUF_ROLLBACK", 7),
        ("TUF_EXPIRED", 7),
        ("TUF_DELEGATION", 7),
        ("TUF_TARGET_MISMATCH", 7),
        // Plugins (8A, spec §13).
        ("MANIFEST_TOO_LARGE", 2),
        ("REGISTRY_AMBIGUOUS", 2),
        ("PLUGIN_MANIFEST_INVALID", 3),
        ("PLUGIN_CONTRIBUTION_UNSUPPORTED", 3),
        ("PACKAGE_UNSAFE", 3),
        ("PACKAGE_TOO_LARGE", 3),
        ("PLUGIN_HOST_API", 3),
        ("PLUGIN_PLATFORM", 3),
        ("PLUGIN_NODE_VERSION", 3),
        ("PLUGIN_HOST_TOO_OLD", 3),
        ("PLAN_EXPIRED", 3),
        ("PLAN_MISMATCH", 3),
        ("PLUGIN_NOT_INSTALLED", 3),
        ("PLUGIN_ALREADY_INSTALLED", 3),
        ("PLUGIN_DOWNGRADE_REFUSED", 3),
        ("PLUGIN_BUNDLED", 3),
        ("REGISTRY_STALE", 5),
        ("PLUGIN_DISABLED", 5),
        ("PLUGIN_RUNTIME_UNAVAILABLE", 5),
        ("TOO_MANY_PLANS", 5),
        ("TOO_MANY_SUGGESTIONS", 5),
        ("PLUGIN_REVOKED", 7),
        ("PLUGIN_BUNDLED_MISMATCH", 7),
        ("COPYLEFT_NOT_ACCEPTED", 7),
        ("THIRD_PARTY_CODE_NOT_ACCEPTED", 7),
        // Workflows (8L Task 11, fc §3.9, §9).
        ("WORKFLOW_UNKNOWN", 3),
        ("WORKFLOW_STEP_FAILED", 4),
        ("WORKFLOW_NOT_ENABLED", 5),
        ("WORKFLOW_CHANGED", 5),
    ] {
        assert_eq!(exit_code(code, None), exit, "{code}");
    }
    assert_eq!(exit_code("TRACK_LOCKED", None), 3);
    assert_eq!(exit_code("OVERWRITE_SPLITS_ITEM", None), 3);
    assert_eq!(exit_code("NOT_ADJACENT", None), 3);
    for code in [
        "ALREADY_LINKED",
        "SLIDE_BLOCKED",
        "MOVE_INTO_ITSELF",
        "LINK_LEGS_OVERLAP",
        "TRANSITION_NO_HANDLES",
        "TRANSITION_EXISTS",
        "TRANSITION_INVALID",
        "TRACK_NOT_EMPTY",
        "TIMELINE_NOT_EMPTY",
        "TIMELINE_NESTED",
        "PARAM_UNKNOWN",
        "PARAM_TYPE",
        "SLOT_UNKNOWN",
        "PARAM_ANIMATED",
        "PARAM_NOT_ANIMATABLE",
        "KEYFRAME_EXISTS",
        "BIN_NOT_EMPTY",
        "BIN_CYCLE",
        "NESTED_CYCLE",
        "NESTED_TOO_LARGE",
    ] {
        assert_eq!(exit_code(code, None), 3, "{code}");
    }
    for code in [
        "SERVER_UNAVAILABLE",
        "SERVER_RUNNING",
        "SERVER_START_FAILED",
        "SERVER_TIMEOUT",
        "ENGINE_CLOSED",
        "ENGINE_BUSY",
        "SERVER_SHUTTING_DOWN",
        "CANCELLED",
    ] {
        assert_eq!(exit_code(code, None), 5, "{code}");
    }
    for code in [
        "INTERNAL",
        "SOMETHING_NEW",
        "PROTOCOL_ERROR",
        "PROTOCOL_MISMATCH",
        "DB_ERROR",
        "IO_ERROR",
    ] {
        assert_eq!(exit_code(code, None), 6, "{code}");
    }
    for code in [
        "PROJECT_NOT_FOUND",
        "PROJECT_EXISTS",
        "PROJECT_INVALID",
        "BRANCH_NOT_FOUND",
        "PROJECT_DB_MISSING",
        "PROJECT_DB_MISMATCH",
        "SERVER_DATA_UNSAFE",
        "SERVER_DATA_NOT_LOCAL",
        "PROJECT_DIR_UNWRITABLE",
        "INVALID_NAME",
        "INVALID_PATH",
        "IDEM_KEY_REUSED",
        "DB_TOO_NEW",
        "NOT_A_PROJECT_DB",
        "NEWER_FORMAT",
        "INVALID_FORMAT",
        "REPLAY_FAILED",
        "CLIP_OVERLAP",
        "CLIP_EMPTY",
        "CLIP_NEGATIVE",
        "INVALID_ID",
        "BINDINGS_MISMATCH",
        "PROJECT_COPY",
        "PROJECT_ORIGINAL_UNREACHABLE",
        "NAME_TAKEN",
        "BRANCH_ARCHIVED",
        "NOTHING_TO_UNDO",
        "NOTHING_TO_REDO",
        "FONT_INVALID",
        "FONT_NOT_IN_CATALOG",
        "FONT_CATALOG_INVALID",
    ] {
        assert_eq!(exit_code(code, None), 3, "{code}");
    }
}

/// 5E Decision 26: the review codes and the protected-branch refusal.
#[test]
fn review_codes_follow_decision_26() {
    for code in ["REVIEW_NOT_FOUND", "REVIEW_UNDECIDED"] {
        assert_eq!(exit_code(code, None), 3, "{code}");
    }
    for code in [
        "REVIEW_STALE",
        "REVIEW_HAS_CONFLICTS",
        "REVIEW_CLOSED",
        "REVIEW_LIMIT",
        "AUTO_MERGE_UNAVAILABLE",
    ] {
        assert_eq!(exit_code(code, None), 4, "{code}");
    }
    assert_eq!(exit_code("POLICY_BUSY", None), 5);
    assert_eq!(exit_code("BRANCH_PROTECTED", None), 7);
}

#[test]
fn job_codes_follow_decision_41() {
    for code in [
        "INVALID_REQUEST",
        "JOB_KIND_UNKNOWN",
        "JOB_PARAMS_INVALID",
        "JOB_NOT_FOUND",
        "JOBHOST_STATE",
    ] {
        assert_eq!(exit_code(code, None), 3, "{code}");
    }
    // A job that ended without succeeding (the old `JOB_RESULT_CODES`).
    for code in [
        "JOB_FAILED",
        "JOB_CANCELLED",
        "JOB_INTERRUPTED",
        "WORKER_CRASHED",
        "WORKER_HUNG",
        "JOB_STALLED",
        "JOB_TIMEOUT",
        "POISON_ITEM",
        "HELPER_FAILED",
        "PLUGIN_CRASHED",
        "PLUGIN_TIMEOUT",
        "PLUGIN_PROTOCOL",
        "PLUGIN_OUTPUT_INVALID",
        "PLUGIN_COMMAND_FAILED",
    ] {
        assert_eq!(exit_code(code, None), 4, "{code}");
    }
    for code in [
        "JOB_QUEUE_FULL",
        "WORKER_UNAVAILABLE",
        "WORKER_PROTOCOL_MISMATCH",
        "WAIT_TIMEOUT",
        "RESOURCE_STUCK",
        "WORKER_OOM",
    ] {
        assert_eq!(exit_code(code, None), 5, "{code}");
    }
    // Only in `reply` errors to a worker: never an exit of their own.
    for code in ["UNKNOWN_MESSAGE", "CALL_LIMIT"] {
        assert_eq!(exit_code(code, None), 6, "{code}");
    }
}

#[test]
fn plugin_job_codes_exit_4() {
    // What a plugin process answers for its own failures (8B cross-SDK contract): a command's
    // non-protocol failure, a job file that is not what was declared.
    for code in [
        "PLUGIN_CRASHED",
        "PLUGIN_TIMEOUT",
        "PLUGIN_PROTOCOL",
        "PLUGIN_COMMAND_FAILED",
        "PLUGIN_OUTPUT_INVALID",
    ] {
        assert_eq!(exit_code(code, None), 4, "{code}");
    }
}

/// Under the output check a command with no registry row fails loudly (arch D54, #325):
/// skipping it would let its answer go unchecked.
#[test]
fn a_command_with_no_row_under_the_check_is_internal() {
    let Err(e) = declaration(Some("no.such.command"), true) else {
        panic!("a command with no row passed under the check");
    };
    assert_eq!(e.code, "INTERNAL");
    assert_eq!(e.details["command"], "no.such.command", "{e:?}");
    assert_eq!(exit_code(&e.code, e.class.as_deref()), 6);
    // Without the check, or without a command (the map), nothing is declared.
    assert!(matches!(
        declaration(Some("no.such.command"), false),
        Ok(None)
    ));
    assert!(matches!(declaration(None, true), Ok(None)));
    let Ok(Some((id, _))) = declaration(Some("status"), true) else {
        panic!("status has a row");
    };
    assert_eq!(id, "status");
}

/// Task 3b (#323): a reader's own row wins over the wire class; the wire class decides only a
/// code this `fin` does not know; an unknown class value, or none, is internal.
#[test]
fn exit_code_takes_the_wire_class_only_for_an_unknown_code() {
    // A known code with a contradictory wire class: the row wins.
    assert_eq!(exit_code("CONFLICT", Some("unavailable")), 4);
    assert_eq!(exit_code("SCOPE_DENIED", Some("internal")), 7);
    // An unknown code with a valid class: the class decides.
    assert_eq!(exit_code("NO_SUCH_CODE_EVER", Some("unavailable")), 5);
    assert_eq!(exit_code("NO_SUCH_CODE_EVER", Some("pending")), 8);
    // An unknown class value, or none: internal.
    assert_eq!(exit_code("NO_SUCH_CODE_EVER", Some("sometimes")), 6);
    assert_eq!(exit_code("NO_SUCH_CODE_EVER", Some("Unavailable")), 6);
    assert_eq!(exit_code("NO_SUCH_CODE_EVER", None), 6);
}

/// `error` exits by the error's wire class when its code is unknown here (Task 3b).
#[test]
fn error_exits_by_the_carried_class() {
    let mut e = CoreError::new("NO_SUCH_CODE_EVER", "a newer server's code");
    assert_eq!(error(&e), 6);
    e.class = Some("unavailable".into());
    assert_eq!(error(&e), 5);
    let mut known = CoreError::new("CONFLICT", "m");
    known.class = Some("unavailable".into());
    assert_eq!(error(&known), 4);
}
