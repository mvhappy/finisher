//! Plan 7G Task 1: the codes 7G reserves and the size of the map. The flag contract of the 7G
//! commands (Decisions 1–2) is `new_7g_rows_flags` in `src/registry_agent_tests.rs`, which reads
//! `AGENT7G_COMMANDS` itself.

mod support;

use support::{fin, real_tempdir};

#[test]
fn codes_reserved() {
    for code in ["ASSET_UPDATE_INVALID", "GUIDE_TOPIC_UNKNOWN"] {
        let row = fin_errors::find(code).unwrap_or_else(|| panic!("{code}: a catalogue row"));
        assert_eq!(row.class, fin_errors::Class::Validation, "{code}: exit 3");
    }
}

#[test]
fn map_margin_recorded() {
    let (_guard, dir) = real_tempdir();
    let run = fin(&dir, &dir, &[]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let tokens = run.stdout.len() / 4;
    // The margin under 1,500 tokens that plan 7G records in Task 1's As built note.
    eprintln!(
        "map: {} chars, {tokens} tokens (chars/4), margin {}",
        run.stdout.len(),
        1500 - tokens as i64
    );
    assert!(tokens < 1500, "map is {tokens} tokens");
}
