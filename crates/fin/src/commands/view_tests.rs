//! `fin status`'s `autoRefreshed` (6E plan Task 29): the server's automatic refreshes since the
//! project opened, those of the branch shown, each `{asset, refreshedAt, txId}`.

use serde_json::json;

use super::view::refreshed_rows;

#[test]
fn auto_refresh_notice_and_status() {
    let st = json!({ "autoRefreshed": [
        { "asset": "a1", "refreshedAt": 5, "txId": "t1", "branch": "main" },
        { "asset": "a2", "refreshedAt": 6, "txId": "t2", "branch": "b1" },
        { "asset": "a3", "refreshedAt": 7, "txId": "t3", "branch": "main" },
    ] });
    assert_eq!(
        refreshed_rows(&st, "main"),
        [
            json!({ "asset": "a1", "refreshedAt": 5, "txId": "t1" }),
            json!({ "asset": "a3", "refreshedAt": 7, "txId": "t3" })
        ]
    );
    // A server before Task 29 sends none: an empty list.
    assert!(refreshed_rows(&json!({}), "main").is_empty());
}
