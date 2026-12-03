//! The handbook's rows are generated from `HOST_FEATURES` (P0 Task 6, fc §2.4 gate 4): one row
//! per feature in table order, its text read from the Rust types, never written twice.

use fin_plugin_api::features::{Feature, HOST_FEATURES, PENDING_FEATURES};
use fin_plugin_api::handbook::{missing_summaries, render_markdown, rows, rows_for};
use fin_plugin_api::protocol::HostMethod;

#[test]
fn one_row_per_host_feature_in_order() {
    let ids: Vec<String> = rows().iter().map(|r| r.feature.to_string()).collect();
    let want: Vec<String> = HOST_FEATURES
        .iter()
        .map(|f| f.id().to_string())
        .chain(PENDING_FEATURES.iter().map(|(f, _)| f.id().to_string()))
        .collect();
    assert!(!want.is_empty());
    assert_eq!(ids, want);
}

#[test]
fn every_consumed_kind_has_a_summary() {
    let kinds: Vec<_> = rows().into_iter().filter(|r| r.area == "kind").collect();
    let served = kinds.iter().filter(|r| r.reserved.is_none()).count();
    assert_eq!(
        served, 23,
        "the nine consumed kinds and 8K's fourteen UI kinds"
    );
    // A kind typed before it is served (`PENDING_FEATURES`) carries its text all the same.
    for r in kinds {
        assert!(
            !r.summary.trim().is_empty(),
            "kind {} has no summary: give its contribution item type a doc comment",
            r.name
        );
        assert!(r.schema.is_some(), "kind {} has no schema", r.name);
    }
}

#[test]
fn an_empty_description_fails_naming_the_kind() {
    let mut all = rows();
    let row = all
        .iter_mut()
        .find(|r| r.feature == *"kind:hooks")
        .expect("kind:hooks");
    row.summary = String::new();
    assert_eq!(missing_summaries(&all), vec!["kind:hooks".to_owned()]);
    assert!(missing_summaries(&rows()).is_empty());
}

#[test]
fn every_served_method_has_a_summary() {
    let calls: Vec<_> = rows().into_iter().filter(|r| r.area == "call").collect();
    assert_eq!(calls.len(), HostMethod::ALL.len());
    for r in calls {
        assert!(
            !r.summary.trim().is_empty(),
            "method {} has no summary",
            r.name
        );
        assert!(r.schema.is_some(), "method {} has no params schema", r.name);
    }
}

#[test]
fn every_field_has_a_summary() {
    let fields: Vec<_> = rows().into_iter().filter(|r| r.area == "field").collect();
    assert_eq!(fields.len(), 12);
    for r in fields {
        assert!(
            !r.summary.trim().is_empty(),
            "field {} has no summary",
            r.name
        );
    }
}

#[test]
fn requires_line_is_the_feature_id() {
    let all = rows();
    let analyzers = all
        .iter()
        .find(|r| r.feature == *"kind:analyzers")
        .expect("kind:analyzers");
    assert_eq!(analyzers.requires_line, r#""requires": ["kind:analyzers"]"#);
    for r in &all {
        assert_eq!(
            r.requires_line,
            format!("\"requires\": [\"{}\"]", r.feature)
        );
        assert_eq!(format!("{}:{}", r.area, r.name), r.feature.to_string());
    }
}

#[test]
fn pending_features_listed_as_reserved() {
    assert_eq!(
        rows().iter().filter(|r| r.reserved.is_some()).count(),
        PENDING_FEATURES.len()
    );
    let some = rows_for(
        &[Feature::Call(HostMethod::Log)],
        &[(Feature::Call(HostMethod::NetFetch), "8Z")],
    );
    assert_eq!(some.len(), 2);
    assert_eq!(some[0].reserved, None);
    assert_eq!(some[1].feature, *"call:net.fetch");
    assert_eq!(some[1].reserved.as_deref(), Some("8Z"));
    let page = render_markdown(&some);
    assert!(page.contains("Reserved"), "{page}");
    assert!(page.contains("8Z"), "{page}");
}

#[test]
fn the_page_lists_every_row_and_is_deterministic() {
    let all = rows();
    let page = render_markdown(&all);
    for r in &all {
        assert!(
            page.contains(&r.requires_line),
            "{} missing from the page",
            r.feature
        );
    }
    assert_eq!(page, render_markdown(&rows()));
    assert!(page.ends_with('\n') && !page.ends_with("\n\n"));
}
