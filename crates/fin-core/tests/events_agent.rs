//! The agent kinds (sub-project 7A Task 1; spec §12.2): versions, round trips, redaction,
//! blobs, the agent name tables, provenance and the txId cap; `agent.toolCall` v2 in the
//! neutral shape, v1 read as v2, and stored names outside the tables kept (#322 Task 6).

use fin_core::events::class::{CONTENT, is_valid_name};
use fin_core::events::names::{
    AGENT_MODELS, AGENT_PROVIDERS, AGENT_ROLES, AGENT_TOOLS, AGENT_UPSTREAMS, CLI_COMMANDS,
    MEDIA_TYPES,
};
use fin_core::events::payloads::*;
use fin_core::events::*;
use serde_json::{Value, json};

const SESSION: &str = "01JC0000000000000000000003";
const TX: &str = "01JC0000000000000000000002";

fn key(data: &[u8]) -> [u8; 16] {
    let full = blake3::keyed_hash(&[9; 32], data);
    full.as_bytes()[..16].try_into().unwrap()
}

fn h(c: char) -> Hashed {
    Hashed::parse(&format!("k1:{}", c.to_string().repeat(32))).unwrap()
}

fn id(s: &str) -> IdRef {
    IdRef::classify(s).unwrap()
}

fn blob(b: u8) -> BlobRef {
    BlobRef {
        hash: BlobHash::from_bytes(&[b; 32]),
        bytes: 5000 + u64::from(b),
        media_type: MEDIA_TYPES.get("application/json").unwrap(),
    }
}

/// An image a model was shown (#329): its decoded bytes as an `image/png` blob.
fn png(b: u8) -> BlobRef {
    BlobRef {
        hash: BlobHash::from_bytes(&[b; 32]),
        bytes: 3_000_000 + u64::from(b),
        media_type: MEDIA_TYPES.get("image/png").unwrap(),
    }
}

fn inline(v: Value) -> Option<Content<Body>> {
    Some(Content(Body::Inline(v)))
}

fn blobbed(b: u8) -> Option<Content<Body>> {
    Some(Content(Body::Blob(blob(b))))
}

fn session() -> AgentSession {
    AgentSession {
        session_id: id(SESSION),
        phase: SessionPhase::Started,
        harness: Harness::Builtin.into(),
        provider: AGENT_PROVIDERS.get("openrouter").unwrap(),
        model: AGENT_MODELS.get("claude-sonnet-5-5").unwrap(),
        model_hash: None,
        weights: Weights::Closed.into(),
        sign_in: Some(SignIn::Key),
        role: AGENT_ROLES.get("editor").unwrap(),
        mode: AgentMode::Auto,
        parent: Some(id("01JC0000000000000000000009")),
        trigger: SessionTrigger::Subagent.into(),
        reason: None,
        totals: None,
    }
}

fn turn() -> AgentTurn {
    AgentTurn {
        turn_id: id("01JC0000000000000000000005"),
        run_id: id("01JC0000000000000000000007"),
        seq: 0,
        parent_turn_id: Some(id("01JC0000000000000000000004")),
        harness: Harness::Builtin.into(),
        provider: AGENT_PROVIDERS.get("openrouter").unwrap(),
        model: Name::OTHER,
        model_hash: Some(h('3')),
        weights: Weights::Open.into(),
        upstream: Some(AGENT_UPSTREAMS.get("mistral").unwrap()),
        upstream_hash: None,
        input_tokens: 9000,
        output_tokens: 120,
        cache_read_tokens: 8000,
        cache_write_tokens: 900,
        reasoning_tokens: 40,
        latency_ms: 1800,
        ttft_ms: None,
        stop_reason: StopReason::EndTurn,
        cost_micros: Some(310),
        cost_basis: CostBasis::Reported,
        capture: Capture::Exact,
        purpose: None,
        system_hash: Some(h('e')),
        tools_hash: Some(h('f')),
        body_hash: Some(h('b')),
        body_blake3: Some(Content(
            Blake3Hex::parse(&format!("blake3:{}", "c".repeat(64))).unwrap(),
        )),
        messages_delta: inline(json!([{ "role": "user", "content": "tighten the intro" }])),
        output: blobbed(2),
        system: blobbed(3),
        tools: blobbed(4),
        images: Some(Content(vec![png(8), png(9)])),
    }
}

fn provenance() -> Option<Provenance> {
    Some(Provenance {
        harness: Harness::ClaudeCode.into(),
        provider: AGENT_PROVIDERS.get("anthropic").unwrap(),
        model: Name::OTHER,
        model_hash: Some(h('9')),
        weights: Weights::Closed.into(),
    })
}

fn tool_call() -> AgentToolCall {
    AgentToolCall {
        call_id: id("01JC0000000000000000000006"),
        turn_id: id("01JC0000000000000000000005"),
        tool: AGENT_TOOLS.get("workspace").unwrap().into(),
        commands: Vec::new(),
        opaque: false,
        args_hash: h('a'),
        provenance: provenance(),
        args: blobbed(5),
    }
}

fn tool_result(tx_ids: usize) -> AgentToolResult {
    AgentToolResult {
        call_id: id("01JC0000000000000000000006"),
        ok: false,
        code: Some(Code::parse("SESSION_INTERRUPTED").unwrap()),
        exit: Some(-1),
        micros: 5,
        tx_ids: (0..tx_ids).map(|_| id(TX)).collect(),
        attribution: Attribution::Ambiguous,
        provenance: provenance(),
        truncated: true,
        output: blobbed(6),
    }
}

fn approval() -> AgentApproval {
    AgentApproval {
        approval_id: id("01JC0000000000000000000008"),
        session_id: id(SESSION),
        kind: ApprovalKind::Rule.into(),
        decision: ApprovalDecision::Expired,
        by: DecidedBy::Policy,
        latency_ms: 90_000,
        provenance: provenance(),
        subject: blobbed(7),
    }
}

fn agent_samples() -> Vec<AnyPayload> {
    vec![
        session().into(),
        turn().into(),
        tool_call().into(),
        tool_result(3).into(),
        approval().into(),
    ]
}

#[test]
fn agent_kinds_are_at_their_versions() {
    for (name, v) in [
        ("agent.session", 1),
        ("agent.turn", 1),
        ("agent.toolCall", 2),
        ("agent.toolResult", 1),
        ("agent.approval", 1),
    ] {
        let k = kind(name, v).unwrap_or_else(|| panic!("{name} at {v}"));
        assert!(kinds().iter().any(|c| std::ptr::eq(c, k)), "{name} at {v}");
        assert!(!k.reserved, "{name}");
        assert!(kind(name, 0).is_none(), "{name} still at 0");
        assert_eq!(k.sources, [Source::Agent], "{name}");
        let training = matches!(name, "agent.turn" | "agent.toolCall" | "agent.toolResult");
        assert_eq!(k.training_only, training, "{name}");
    }
    assert!(kinds().iter().all(|k| k.name != "agent.editVerdict"));
    assert_eq!(
        require_kind("agent.editVerdict", 0).unwrap_err().code,
        "EVENT_KIND_UNKNOWN"
    );
}

#[test]
fn agent_kinds_round_trip() {
    for p in agent_samples() {
        let spec = p.kind();
        let v = serde_json::to_value(&p).unwrap();
        let back = decode_payload(spec, &v).unwrap_or_else(|e| panic!("{}: {e}", spec.name));
        assert_eq!(back, p, "{}", spec.name);
        assert_eq!(serde_json::to_value(&back).unwrap(), v, "{}", spec.name);
        // Received payloads of the four wire kinds are checked in `events_agent_wire.rs`.
        if !WIRE_KINDS.contains(&spec.name) {
            let received = validate_payload(spec, &v, &key, &ScrubCtx::default()).unwrap();
            assert_eq!(received, p, "{}", spec.name);
        }
    }
    // Inline and blob bodies, both ways round.
    let mut t = turn();
    t.messages_delta = blobbed(1);
    t.output = inline(json!([{ "type": "text", "text": "done" }]));
    let p = AnyPayload::from(t);
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(decode_payload(p.kind(), &v).unwrap(), p);
    // Optional fields are omitted, never null.
    let v = serde_json::to_value(AnyPayload::from(session())).unwrap();
    for absent in ["modelHash", "reason", "totals"] {
        assert!(v.get(absent).is_none(), "{absent}");
    }
    let mut r = tool_result(0);
    r.truncated = false;
    let v = serde_json::to_value(AnyPayload::from(r)).unwrap();
    assert!(v.get("txIds").is_none() && v.get("truncated").is_none());
}

#[test]
fn redact_drops_agent_content() {
    let want: [(&str, &[&str]); 5] = [
        ("agent.session", &[]),
        (
            "agent.turn",
            &[
                "bodyBlake3",
                "messagesDelta",
                "output",
                "system",
                "tools",
                "images",
            ],
        ),
        ("agent.toolCall", &["args"]),
        ("agent.toolResult", &["output"]),
        ("agent.approval", &["subject"]),
    ];
    for (p, (name, content)) in agent_samples().into_iter().zip(want) {
        let spec = p.kind();
        assert_eq!(spec.name, name);
        let full = serde_json::to_value(&p).unwrap();
        let mut v = full.clone();
        redact(spec, &mut v, Purposes::DIAGNOSTICS);
        for c in content {
            assert!(full.get(*c).is_some(), "{name}.{c} was filled");
            assert!(v.get(*c).is_none(), "{name}.{c} survived");
        }
        let kept = full.as_object().unwrap().len() - content.len();
        assert_eq!(v.as_object().unwrap().len(), kept, "{name}");
        // The typed twin agrees.
        let mut typed = p.clone();
        typed.strip_content();
        assert_eq!(serde_json::to_value(&typed).unwrap(), v, "{name}");
        // Training keeps everything.
        let mut all = full.clone();
        redact(spec, &mut all, Purposes::ALL);
        assert_eq!(all, full, "{name}");
    }
    let mut v = serde_json::to_value(AnyPayload::from(turn())).unwrap();
    redact(
        kind("agent.turn", 1).unwrap(),
        &mut v,
        Purposes::DIAGNOSTICS,
    );
    for kept in [
        "systemHash",
        "toolsHash",
        "bodyHash",
        "inputTokens",
        "reasoningTokens",
    ] {
        assert!(v.get(kept).is_some(), "{kept}");
    }
    let mut v = serde_json::to_value(AnyPayload::from(tool_call())).unwrap();
    redact(
        kind("agent.toolCall", 2).unwrap(),
        &mut v,
        Purposes::DIAGNOSTICS,
    );
    assert!(v.get("argsHash").is_some());
}

#[test]
fn blob_refs_listed() {
    let want: [Vec<BlobRef>; 5] = [
        vec![],
        vec![blob(2), blob(3), blob(4), png(8), png(9)],
        vec![blob(5)],
        vec![blob(6)],
        vec![blob(7)],
    ];
    for (p, want) in agent_samples().into_iter().zip(want) {
        let spec = p.kind();
        assert_eq!(
            p.blobs().cloned().collect::<Vec<_>>(),
            want,
            "{}",
            spec.name
        );
        // The schema walk goes in key order (`images` first), so compare it unordered.
        let v = serde_json::to_value(&p).unwrap();
        let key = |b: &BlobRef| format!("{b:?}");
        let mut walked = blob_refs(spec, &v);
        walked.sort_by_key(key);
        let mut want = want;
        want.sort_by_key(key);
        assert_eq!(walked, want, "{}", spec.name);
    }
}

#[test]
fn turn_images_are_additive_content_blobs() {
    // #329: `images` is optional in v1 (a turn without it, as every earlier one, still reads),
    // model input content, and every element is a blob path the journal counts.
    let spec = kind("agent.turn", 1).unwrap();
    let paths = content_paths(spec);
    let images = paths
        .iter()
        .find(|c| c.to_string() == "images")
        .expect("images is a content path");
    assert_eq!(images.kind, Some(ContentKind::ModelInput));
    let mut t = turn();
    t.images = None;
    let v = serde_json::to_value(AnyPayload::from(t.clone())).unwrap();
    assert!(v.get("images").is_none(), "omitted, never null");
    assert_eq!(decode_payload(spec, &v).unwrap(), AnyPayload::from(t));
    let v = serde_json::to_value(AnyPayload::from(turn())).unwrap();
    assert_eq!(v["images"][0]["mediaType"], "image/png");
    assert_eq!(
        blob_refs(spec, &json!({ "images": v["images"].clone() })),
        [png(8), png(9)]
    );
}

#[test]
fn agent_tables_match_patterns() {
    for t in [&AGENT_PROVIDERS, &AGENT_MODELS, &AGENT_ROLES, &AGENT_TOOLS] {
        for e in t.entries() {
            assert!(is_valid_name(e), "{}: {e}", t.table);
        }
        let mut sorted = t.entries().to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), t.entries().len(), "{} repeats", t.table);
        assert!(
            names::TABLES.iter().any(|x| std::ptr::eq(*x, t)),
            "{}",
            t.table
        );
    }
}

#[test]
fn roles_and_tools_tables_have_other() {
    for t in [&AGENT_ROLES, &AGENT_TOOLS, &AGENT_PROVIDERS, &AGENT_MODELS] {
        assert_eq!(t.entries().last(), Some(&"other"), "{}", t.table);
    }
    assert!(AGENT_ROLES.get("editor").is_some() && AGENT_ROLES.get("critic").is_some());
    assert_eq!(AGENT_ROLES.get_or_other("plugin-role"), Name::OTHER);
    assert_eq!(AGENT_TOOLS.get_or_other("bash"), Name::OTHER);
    // A value outside the table: a stored entry keeps it (`StoredName`, #322); the same
    // payload deserialised anywhere else reads it as `other`.
    let mut v = serde_json::to_value(AnyPayload::from(tool_call())).unwrap();
    v["tool"] = json!("teleport");
    v["commands"] = json!(["not.a.command"]);
    let c = stored_call(&v, 2);
    assert_eq!(
        (c.tool.as_str(), c.commands[0].as_str()),
        ("teleport", "not.a.command")
    );
    let c: AgentToolCall = serde_json::from_value(v).unwrap();
    assert_eq!(
        (c.tool.as_str(), c.commands[0].as_str()),
        ("other", "other")
    );
    assert_eq!(CLI_COMMANDS.get("item.trim").unwrap().as_str(), "item.trim");
}

#[test]
fn agent_providers_has_openrouter() {
    for p in ["openrouter", "local", "anthropic", "openai"] {
        assert!(AGENT_PROVIDERS.get(p).is_some(), "{p}");
    }
    let mut v = serde_json::to_value(AnyPayload::from(turn())).unwrap();
    v["upstream"] = json!("some-new-host");
    let AnyPayload::AgentTurn(t) = decode_payload(kind("agent.turn", 1).unwrap(), &v).unwrap()
    else {
        panic!("kind")
    };
    assert_eq!(t.upstream, Some(Name::OTHER));
}

#[test]
fn provenance_on_every_session_and_turn() {
    for (name, extra) in [
        ("agent.session", &[][..]),
        ("agent.turn", &["upstream"][..]),
    ] {
        let schema = (kind(name, 1).unwrap().schema)();
        let required: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect();
        for field in ["harness", "provider", "model", "weights"]
            .iter()
            .chain(extra)
        {
            let prop = &schema["properties"][*field];
            assert!(!prop.is_null(), "{name}.{field} missing");
            assert_ne!(prop["x-fin-class"], json!(CONTENT), "{name}.{field}");
            if *field != "upstream" {
                assert!(required.contains(field), "{name}.{field} optional");
            }
        }
        // Removing any of them makes the payload invalid.
        let full = serde_json::to_value(match name {
            "agent.session" => AnyPayload::from(session()),
            _ => AnyPayload::from(turn()),
        })
        .unwrap();
        for field in ["harness", "provider", "model", "weights"] {
            let mut v = full.clone();
            v.as_object_mut().unwrap().remove(field);
            let spec = kind(name, 1).unwrap();
            assert_eq!(
                decode_payload(spec, &v).unwrap_err().code,
                "EVENT_INVALID",
                "{name} without {field}"
            );
        }
        // They survive diagnostics-only redaction.
        let mut v = full.clone();
        redact(kind(name, 1).unwrap(), &mut v, Purposes::DIAGNOSTICS);
        for field in ["harness", "provider", "model", "weights"]
            .iter()
            .chain(extra)
        {
            assert_eq!(v[*field], full[*field], "{name}.{field}");
        }
    }
    let v = serde_json::to_value(AnyPayload::from(turn())).unwrap();
    assert_eq!(
        (&v["harness"], &v["provider"], &v["weights"], &v["upstream"]),
        (
            &json!("builtin"),
            &json!("openrouter"),
            &json!("open"),
            &json!("mistral")
        )
    );
}

#[test]
fn tx_ids_capped_at_64() {
    let spec = kind("agent.toolResult", 1).unwrap();
    let ok = serde_json::to_value(AnyPayload::from(tool_result(MAX_TOOL_TX_IDS))).unwrap();
    validate_payload(spec, &ok, &key, &ScrubCtx::default()).unwrap();
    let over = serde_json::to_value(AnyPayload::from(tool_result(MAX_TOOL_TX_IDS + 1))).unwrap();
    assert_eq!(
        validate_payload(spec, &over, &key, &ScrubCtx::default())
            .unwrap_err()
            .code,
        "EVENT_INVALID"
    );
    assert_eq!(
        decode_payload(spec, &over).unwrap_err().code,
        "EVENT_INVALID"
    );
    let schema = (spec.schema)();
    assert_eq!(schema["properties"]["txIds"]["maxItems"], json!(64));
}

/// Every model id the bundled catalogue names is in `AGENT_MODELS` (review H2: a subset, not
/// equality; the table is append-only, `agent_tables_are_append_only`).
#[test]
fn catalogue_ids_in_agent_models() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/finisherd/src/agent/catalogue/models.json");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for m in doc["models"].as_array().unwrap() {
        let id = m["id"].as_str().unwrap();
        assert!(
            AGENT_MODELS.get(id).is_some(),
            "{id} is not in AGENT_MODELS"
        );
    }
}

// `agent.toolCall` v2 (#322 Task 6; agent spec §12.2, "Design (2026-11-23, #322)") -----------

const CALL: &str = "01JC0000000000000000000006";
const TURN: &str = "01JC0000000000000000000005";

/// A stored v1 entry as 7A wrote it: `command` guessed from the argv, `args` the raw input.
fn v1_call() -> Value {
    json!({
        "callId": CALL, "turnId": TURN, "tool": "fin", "command": "item.trim", "argsHash": h('a'),
        "args": { "inline": { "argv": ["item", "trim", "c1"] } },
    })
}

/// A stored v2 entry: a Claude Code `Bash` line running two `fin`s.
fn v2_call() -> Value {
    json!({
        "callId": CALL, "turnId": TURN, "tool": "shell", "commands": ["clip.insert", "item.trim"],
        "opaque": true, "argsHash": h('a'),
        "args": { "inline": {
            "commands": [
                { "id": "clip.insert", "argv": ["clip", "insert", "--asset", "a1"] },
                { "id": "item.trim", "argv": ["item", "trim", "c1"] },
            ],
            "raw": { "tool": "Bash", "input": { "command": "fin clip insert --asset a1 && fin item trim c1" } },
        } },
    })
}

/// A stored entry read back through the stored-entry deserialiser (`decode_payload`).
fn stored_call(v: &Value, kv: u16) -> AgentToolCall {
    match decode_payload(kind("agent.toolCall", kv).unwrap(), v) {
        Ok(AnyPayload::AgentToolCall(c)) => *c,
        other => panic!("{other:?}"),
    }
}

fn strs(names: &[StoredName]) -> Vec<&str> {
    names.iter().map(StoredName::as_str).collect()
}

#[test]
fn tool_call_v1_is_read_only() {
    let v2 = kind("agent.toolCall", 2).unwrap();
    let v1 = kind("agent.toolCall", 1).expect("v1 entries stay readable");
    assert!(
        !kinds().iter().any(|k| std::ptr::eq(k, v1)),
        "v1 is not a current kind"
    );
    assert!(v1.training_only && !v1.reserved);
    // Read as v2; never received.
    assert!(std::ptr::eq(
        decode_payload(v1, &v1_call()).unwrap().kind(),
        v2
    ));
    assert_eq!(
        validate_payload(v1, &v1_call(), &key, &ScrubCtx::default())
            .unwrap_err()
            .code,
        "EVENT_KIND_UNKNOWN"
    );
    // A v1 line is still redacted and its blobs listed by its own schema.
    let mut v = v1_call();
    v["args"] = json!({ "blob": blob(5) });
    assert_eq!(blob_refs(v1, &v), [blob(5)]);
    redact(v1, &mut v, Purposes::DIAGNOSTICS);
    assert!(v.get("args").is_none() && v.get("argsHash").is_some());
}

#[test]
fn tool_call_v2_round_trips() {
    let spec = kind("agent.toolCall", 2).unwrap();
    let v = v2_call();
    let p = decode_payload(spec, &v).unwrap();
    assert_eq!(serde_json::to_value(&p).unwrap(), v);
    let AnyPayload::AgentToolCall(c) = &p else {
        panic!("kind")
    };
    assert_eq!(c.tool.as_str(), "shell");
    assert_eq!(strs(&c.commands), ["clip.insert", "item.trim"]);
    assert!(c.opaque && c.tool.is_known() && c.commands.iter().all(StoredName::is_known));
    // No command, not opaque, no content: each is left out, never null or false.
    let mut bare = v.clone();
    for k in ["commands", "opaque", "args"] {
        bare.as_object_mut().unwrap().remove(k);
    }
    let back = serde_json::to_value(decode_payload(spec, &bare).unwrap()).unwrap();
    assert_eq!(back, bare);
    // `command` is v1's: a v2 entry has none.
    assert!((spec.schema)()["properties"].get("command").is_none());
}

#[test]
fn a_v1_entry_reads_as_v2() {
    let c = stored_call(&v1_call(), 1);
    assert_eq!(
        (c.tool.as_str(), strs(&c.commands)),
        ("fin", vec!["item.trim"])
    );
    assert!(!c.opaque);
    assert_eq!(c.args_hash, h('a'));
    // Nothing is invented: the content stays the raw input it was.
    assert_eq!(c.args, inline(json!({ "argv": ["item", "trim", "c1"] })));
    let out = serde_json::to_value(AnyPayload::from(c)).unwrap();
    assert!(out.get("command").is_none());
    assert_eq!(out["commands"], json!(["item.trim"]));
    // No command: no commands.
    let mut none = v1_call();
    none.as_object_mut().unwrap().remove("command");
    assert!(stored_call(&none, 1).commands.is_empty());
    // Hashed-only content stays so, and absent content stays absent.
    let mut hashed = v1_call();
    hashed["args"] = json!({ "blob": blob(5) });
    assert_eq!(stored_call(&hashed, 1).args, blobbed(5));
    hashed.as_object_mut().unwrap().remove("args");
    assert_eq!(stored_call(&hashed, 1).args, None);
    // A v1 name outside its table is kept too.
    let mut future = v1_call();
    future["tool"] = json!("futureTool");
    future["command"] = json!("future.cmd");
    let c = stored_call(&future, 1);
    assert_eq!(
        (c.tool.as_str(), strs(&c.commands)),
        ("futureTool", vec!["future.cmd"])
    );
}

#[test]
fn stored_names_outside_the_tables_are_kept() {
    let mut v = v2_call();
    v["tool"] = json!("futureTool");
    v["commands"] = json!(["future.cmd", "item.trim"]);
    let c = stored_call(&v, 2);
    assert_eq!(c.tool.as_str(), "futureTool");
    assert!(!c.tool.is_known() && c.tool.name().is_none());
    assert!(!c.commands[0].is_known() && c.commands[1].is_known());
    assert_eq!(strs(&c.commands), ["future.cmd", "item.trim"]);
    assert_eq!(serde_json::to_value(AnyPayload::from(c)).unwrap(), v);
    // The other kind lists of §12.2: harness, weights, trigger, approval kind.
    // (kind, a stored payload, the fields set to a value no table holds)
    type Edit = (&'static str, Value, &'static [(&'static str, &'static str)]);
    let edits: [Edit; 4] = [
        (
            "agent.session",
            serde_json::to_value(AnyPayload::from(session())).unwrap(),
            &[
                ("harness", "futureHarness"),
                ("weights", "partlyOpen"),
                ("trigger", "schedule"),
            ],
        ),
        (
            "agent.turn",
            serde_json::to_value(AnyPayload::from(turn())).unwrap(),
            &[("harness", "futureHarness"), ("weights", "partlyOpen")],
        ),
        (
            "agent.approval",
            serde_json::to_value(AnyPayload::from(approval())).unwrap(),
            &[("kind", "quota")],
        ),
        (
            "agent.toolResult",
            serde_json::to_value(AnyPayload::from(tool_result(1))).unwrap(),
            &[],
        ),
    ];
    for (name, mut v, fields) in edits {
        for (f, value) in fields {
            v[*f] = json!(value);
        }
        if v.get("provenance").is_some() {
            v["provenance"]["harness"] = json!("futureHarness");
            v["provenance"]["weights"] = json!("partlyOpen");
        }
        let back =
            decode_payload(kind(name, 1).unwrap(), &v).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(serde_json::to_value(back).unwrap(), v, "{name}");
    }
    // Outside the stored-entry deserialiser a payload type reads them as `other`, as `Name`.
    let direct: AgentToolCall = serde_json::from_value(v).unwrap();
    assert_eq!(
        (direct.tool.as_str(), strs(&direct.commands)),
        ("other", vec!["other", "item.trim"])
    );
    assert_eq!(direct.tool.name(), Some(Name::OTHER));
}

#[test]
fn a_stored_name_must_fit_the_name_pattern() {
    let spec = kind("agent.toolCall", 2).unwrap();
    let long = format!("f{}", "x".repeat(64));
    for bad in [
        long.as_str(),
        "FutureTool",
        "future tool",
        "",
        "fütur",
        "9lives",
    ] {
        let mut v = v2_call();
        v["tool"] = json!(bad);
        assert_eq!(
            decode_payload(spec, &v).unwrap_err().code,
            "EVENT_INVALID",
            "tool {bad:?}"
        );
        let mut v = v2_call();
        v["commands"] = json!([bad]);
        assert_eq!(
            decode_payload(spec, &v).unwrap_err().code,
            "EVENT_INVALID",
            "command {bad:?}"
        );
        let mut s = serde_json::to_value(AnyPayload::from(session())).unwrap();
        s["harness"] = json!(bad);
        assert_eq!(
            decode_payload(kind("agent.session", 1).unwrap(), &s)
                .unwrap_err()
                .code,
            "EVENT_INVALID",
            "harness {bad:?}"
        );
    }
    // 64 bytes is the most.
    let mut v = v2_call();
    v["tool"] = json!(&long[..64]);
    assert_eq!(stored_call(&v, 2).tool.as_str(), &long[..64]);
    // At most 16 commands.
    let mut v = v2_call();
    v["commands"] = json!(vec!["item.trim"; MAX_TOOL_COMMANDS]);
    assert_eq!(stored_call(&v, 2).commands.len(), 16);
    v["commands"] = json!(vec!["item.trim"; MAX_TOOL_COMMANDS + 1]);
    assert_eq!(decode_payload(spec, &v).unwrap_err().code, "EVENT_INVALID");
}

/// The tolerant read is the stored one only: a received payload of a kind holding a
/// `StoredName` always goes through its wire form, whose names go through the tables.
#[test]
fn every_kind_holding_a_stored_name_is_a_wire_kind() {
    let mut holding = Vec::new();
    // The read-only versions too: one whose name were no wire kind would be decoded as stored
    // on a received path (#322 review).
    for k in kinds().iter().chain(LEGACY_KINDS) {
        let schema = (k.schema)();
        let refs = schema["$defs"].get("StoredName").is_some();
        if refs {
            assert!(
                WIRE_KINDS.contains(&k.name),
                "{} holds a StoredName",
                k.name
            );
            holding.push((k.name, k.version));
        }
    }
    assert_eq!(
        holding,
        [
            ("agent.session", 1),
            ("agent.turn", 1),
            ("agent.toolCall", 2),
            ("agent.toolResult", 1),
            ("agent.approval", 1),
            ("agent.toolCall", 1)
        ]
    );
    let def = &(kind("agent.toolCall", 2).unwrap().schema)()["$defs"]["StoredName"];
    assert_eq!(def["pattern"], json!(class::NAME_PATTERN));
    assert_eq!(def["x-fin-class"], json!("meta"));
}

/// `Name`'s compile-fail doctests stay (run by `cargo test --doc`), and `StoredName` has its own.
#[test]
fn name_and_stored_name_keep_their_compile_fail_doctests() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/events/class.rs");
    let class = std::fs::read_to_string(path).unwrap();
    assert!(class.matches("```compile_fail").count() >= 8);
    for case in [
        "let n: fin_core::events::Name = serde_json::from_str(",
        "let n: fin_core::events::StoredName = serde_json::from_str(",
        "fin_core::events::StoredName::Unknown(",
    ] {
        assert!(class.contains(case), "{case}");
    }
}

/// The serde names of a closed enum, from its schema (`enum`, or `oneOf` of `const`/`enum` when
/// a variant has docs).
fn enum_names(schema: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut take = |v: &Value| {
        for n in v["enum"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(v.get("const"))
        {
            out.push(n.as_str().unwrap().to_string());
        }
    };
    take(schema);
    for v in schema["oneOf"].as_array().into_iter().flatten() {
        take(v);
    }
    out
}

/// #322 review: each closed list of the wire forms and its `StoredName` table agree, so a new
/// variant cannot be stored as `other` by `From<enum> for StoredName` unnoticed.
#[test]
fn closed_lists_and_their_tables_agree() {
    fn check<T>(table: &names::NameTable)
    where
        T: schemars::JsonSchema + serde::de::DeserializeOwned + Into<StoredName>,
    {
        let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap();
        let mut want = enum_names(&schema);
        assert!(!want.is_empty(), "{}: no names in {schema}", table.table);
        for n in &want {
            assert!(table.get(n).is_some(), "{} lacks {n:?}", table.table);
            let value: T = serde_json::from_value(json!(n)).unwrap();
            let stored: StoredName = value.into();
            assert_eq!(stored.as_str(), n, "{}", table.table);
            assert!(stored.is_known(), "{}", table.table);
        }
        let mut entries: Vec<String> = table.entries().iter().map(|e| e.to_string()).collect();
        want.sort();
        entries.sort();
        assert_eq!(
            entries, want,
            "{} holds a name its enum has not",
            table.table
        );
    }
    check::<Harness>(&names::AGENT_HARNESSES);
    check::<Weights>(&names::AGENT_WEIGHTS);
    check::<SessionTrigger>(&names::AGENT_TRIGGERS);
    check::<ApprovalKind>(&names::APPROVAL_KINDS);
}

/// #322 review: finisherd's cut of a journaled call's command ids is fin-core's cap.
#[test]
fn journal_commands_cap_matches_finisherd() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/finisherd/src/agent/tool-call.ts");
    let text = std::fs::read_to_string(path).unwrap();
    let line = text
        .lines()
        .find_map(|l| l.strip_prefix("export const JOURNAL_COMMANDS_MAX = "))
        .expect("tool-call.ts exports JOURNAL_COMMANDS_MAX");
    let n: usize = line.trim_end_matches(';').parse().unwrap();
    assert_eq!(n, MAX_TOOL_COMMANDS);
}
