//! The details of the time refusals (`time`). Each takes the op and job relays (module docs of
//! [`super`]).

use serde_json::Value;

use crate::details_type;

details_type! {
    /// `INVALID_TIME`: a time that does not parse (`input`, with the `canonical` form of a
    /// rational written otherwise, and the JSON pointer `path` to it in a decoded document,
    /// `check_canonical_times`), or a request field that is not a time (`field`, the `value` as
    /// sent: any JSON, since a non-string is refused too). The preview's demuxer sends `{}` for a
    /// time that is no rational.
    "INVALID_TIME" InvalidTime {} ? {
        input: String,
        canonical: String,
        path: String,
        field: String,
        value: Value,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `TIME_OVERFLOW`: a rational time or a sample index past 64 bits; `input` the time as
    /// written when a parse overflowed (`fin` adds the flag's `field`), else `{}`.
    "TIME_OVERFLOW" TimeOverflow {} ? {
        input: String,
        field: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}
