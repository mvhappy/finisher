//! The details of `INVALID_OP`, the structural refusal of an op, a transaction, a record or a
//! request: raised by every op and by the store, fin-node, `fin` and the server, each site
//! naming what it refuses with a few of these keys. Every key is optional.

use serde_json::Value;

use crate::Rational;
use crate::details_type;

details_type! {
    /// `INVALID_OP`. What is refused: an `op` (its name), a `field` (with the `reason`, or the
    /// JSON pointer `path`, of the refusal; `canonical`: the spelling to send instead, for
    /// `reason: notCanonical`), a `txId`, an entity (`item`, `id`, `asset`, `track`,
    /// `timeline`, `transition`, `effect`, `style`, a `group` of links or of recovery, a
    /// `branch`), a font pin's `key` (its `face`, `sha256` and `size`, or its `source` as stored,
    /// any JSON), a caption's words (`word`, `codePoint`, `start`, `end`, `actual`, `max`), a
    /// count over its `max`, a history request (`from`, `into`, `to`, `afterSeq`, `stack`, `at`,
    /// `head`, `name`, `archived`), a recover group's `problems` and `parent`, an ACL pair
    /// (`path`, `owner`, `why`, `problem`), a scaled picture's `width` and `height`. `kind` is
    /// the asset's, item's, effect's or transition's kind; `reason: notYet` marks what this
    /// model cannot do yet.
    "INVALID_OP" InvalidOp {} ? {
        op: String,
        field: String,
        reason: String,
        canonical: String,
        path: String,
        tx_id: String,
        item: String,
        id: String,
        asset: String,
        track: String,
        timeline: String,
        transition: String,
        effect: String,
        style: String,
        group: String,
        branch: String,
        between: Vec<String>,
        items: Vec<String>,
        with: String,
        kind: String,
        asset_kind: String,
        item_kind: String,
        generator: String,
        key: String,
        face: String,
        sha256: String,
        size: u64,
        source: Value,
        artifact: String,
        word_range: Vec<u32>,
        word: u64,
        code_point: u32,
        start: Rational,
        end: Rational,
        actual: u64,
        count: u64,
        max: u64,
        max_name_bytes: u64,
        step: u64,
        mirror_of: u64,
        from: String,
        into: String,
        to: String,
        after_seq: u64,
        stack: String,
        at: u64,
        head: u64,
        name: String,
        archived: bool,
        /// The group's conflicts (`rebase::Conflict`s), any JSON: a conflict's `details` are
        /// the refusal's own.
        problems: Value,
        parent: String,
        owner: String,
        why: String,
        problem: String,
        #[serde(rename = "ref")]
        reference: String,
        width: u64,
        height: u64,
        op_index: u64, base_rev: u64, line: u64, seq: u64, segment: String, job: String,
        fix: String,
    }
}
