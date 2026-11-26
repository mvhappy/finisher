use super::*;
use fin_core::Rational;
use std::fs;

fn local(dir: &Path) -> LocalFolder {
    LocalFolder::new(dir.to_path_buf(), crate::storage_kind::StorageKind::Local)
}

#[test]
fn unknown_fields_survive_a_rewrite() {
    let json = r#"{"id":"x","name":"n","schemaVersion":1,"future":{"a":1}}"#;
    let f: ProjectFile = serde_json::from_str(json).unwrap();
    let back = serde_json::to_value(&f).unwrap();
    assert_eq!(back["future"], json!({"a": 1}));
    assert!(back.get("genesis").is_none());
}

/// A folder that shows neither the project file nor `.finisher/`: on a network share
/// retried (refreshing listings first) until another host's new project shows up,
/// within a bound; on a local disk answered at once (a typo).
#[test]
fn a_project_a_network_share_does_not_show_yet_is_retried() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("p");
    let not_found = |r: Result<ProjectFile, StoreError>| match r {
        Err(StoreError::Core(e)) => assert_eq!(e.code, "PROJECT_NOT_FOUND"),
        other => panic!("{other:?}"),
    };
    let t = Instant::now();
    not_found(read_project_file(&dir));
    assert!(t.elapsed() < Duration::from_millis(150), "local: at once");

    network_for_test(Some(Duration::from_secs(10)));
    // Probes that could not be removed are removed by the next attempt or at the end.
    crate::scan::keep_refresh_probes_for_test(true);
    let refreshes = crate::scan::refreshes();
    let genesis = Genesis {
        name: "Demo".into(),
        rate: Rational::from_int(30),
    };
    let file = ProjectFile::new("01jbcdefghjkmnpqrstvwxyz00", genesis, "network".into());
    let creator = std::thread::spawn({
        let dir = dir.clone();
        move || {
            std::thread::sleep(Duration::from_millis(400));
            fs::create_dir(&dir).unwrap();
            write(&local(&dir), &file).unwrap();
        }
    });
    let t = Instant::now();
    assert_eq!(read_project_file(&dir).unwrap().name, "Demo");
    assert!(t.elapsed() >= Duration::from_millis(350));
    creator.join().unwrap();
    assert!(crate::scan::refreshes() > refreshes, "listings refreshed");
    crate::scan::keep_refresh_probes_for_test(false);
    let temps = |d: &Path| {
        fs::read_dir(d)
            .unwrap()
            .filter(|e| crate::names::is_temp(&e.as_ref().unwrap().file_name().to_string_lossy()))
            .count()
    };
    assert_eq!((temps(tmp.path()), temps(&dir)), (0, 0), "no probe left");
    // A folder whose parent is missing too fails at once locally (#58: on this macOS share
    // it is retried, below).
    network_for_test(None);
    let t = Instant::now();
    not_found(read_project_file(&tmp.path().join("typo").join("p")));
    assert!(t.elapsed() < Duration::from_millis(150));
    // Bounded, and never for the once-only read.
    let gone = tmp.path().join("gone");
    network_for_test(Some(Duration::from_millis(300)));
    let t = Instant::now();
    not_found(read_project_file(&gone));
    assert!(t.elapsed() >= Duration::from_millis(300));
    let t = Instant::now();
    not_found(read_project_file_once(&gone));
    assert!(t.elapsed() < Duration::from_millis(150));
    // A missing parent too: retried within the bound, then not found (#58).
    let t = Instant::now();
    not_found(read_project_file(&tmp.path().join("typo").join("p")));
    assert!(t.elapsed() >= Duration::from_millis(300));
    network_for_test(None);
}

/// The per-poll reread never waits out a placeholder's download; the retrying read
/// goes through `fsio::hydrating`.
#[test]
fn only_the_retrying_read_waits_for_a_placeholder() {
    let tmp = tempfile::tempdir().unwrap();
    let genesis = Genesis {
        name: "Demo".into(),
        rate: Rational::from_int(30),
    };
    write(
        &local(tmp.path()),
        &ProjectFile::new("01jbcdefghjkmnpqrstvwxyz00", genesis, "local".into()),
    )
    .unwrap();
    crate::fsio::time_out_next_reads_for_test(1, false);
    assert!(
        read_project_file_once(tmp.path()).is_ok(),
        "not through the hook"
    );
    assert!(matches!(
        read_project_file(tmp.path()),
        Err(StoreError::Io { .. })
    ));
    assert!(read_project_file(tmp.path()).is_ok());
}

#[test]
fn newer_schema_version_is_newer() {
    let json = format!(
        r#"{{"id":"x","name":"n","schemaVersion":{}}}"#,
        SCHEMA_VERSION + 1
    );
    let f: ProjectFile = serde_json::from_str(&json).unwrap();
    assert!(f.is_newer());
    let json = format!(r#"{{"id":"x","name":"n","schemaVersion":{SCHEMA_VERSION}}}"#);
    let f: ProjectFile = serde_json::from_str(&json).unwrap();
    assert!(!f.is_newer());
}

/// Every schema version up to ours reads as current; a newer one without a floor this code
/// meets reads (and is flagged newer) instead of failing, one with such a floor (an additive
/// step's, as this code writes since 9 → 10) is not newer; 0 never existed.
#[test]
fn older_schema_version_still_opens() {
    let tmp = tempfile::tempdir().unwrap();
    let genesis = Genesis {
        name: "Demo".into(),
        rate: Rational::from_int(30),
    };
    let mut file = ProjectFile::new("01jbcdefghjkmnpqrstvwxyz00", genesis, "local".into());
    // A floor this reader meets (written explicitly: since schema 11 the floor is the
    // version, which a new file omits).
    let floor = file.min_schema_version.take().or(Some(SCHEMA_VERSION));
    for v in 1..=SCHEMA_VERSION + 1 {
        file.schema_version = v;
        write(&local(tmp.path()), &file).unwrap();
        let read = read_project_file_once(tmp.path()).unwrap();
        assert_eq!(read.schema_version, v);
        assert_eq!(read.is_newer(), v > SCHEMA_VERSION, "{v}");
    }
    file.min_schema_version = floor;
    write(&local(tmp.path()), &file).unwrap();
    assert!(!read_project_file_once(tmp.path()).unwrap().is_newer());
    file.schema_version = 0;
    write(&local(tmp.path()), &file).unwrap();
    match read_project_file_once(tmp.path()) {
        Err(StoreError::Core(e)) => assert_eq!(e.code, "SCHEMA_VERSION"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn newer_reader_version_is_flagged() {
    let json = format!(
        r#"{{"id":"x","name":"n","schemaVersion":1,"minReaderVersion":{}}}"#,
        FORMAT_VERSION + 1
    );
    let f: ProjectFile = serde_json::from_str(&json).unwrap();
    assert!(f.is_newer());
}
