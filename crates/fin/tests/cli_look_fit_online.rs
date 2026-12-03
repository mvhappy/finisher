//! `fin look` with no `--size` fits the model's image limits (#331, #362): a 4K timeline is
//! drawn at 1500×844 and written as an RGB PNG (opaque), a named `--size` is drawn as named, against a real finisherd and its media
//! worker. Rendering needs a GPU adapter: `FIN_GPU=software` is set for the server; a machine
//! with none skips the rendering checks unless `FIN_REQUIRE_GPU=1`.

use crate::support;

use std::ffi::OsString;

use support::{Server, fin, ok};

fn rendered(run: support::Run) -> Option<serde_json::Value> {
    if run.code != 0 && run.json["error"]["code"] == "GPU_UNAVAILABLE" {
        let required = std::env::var("FIN_REQUIRE_GPU").is_ok_and(|v| v == "1");
        assert!(
            !required,
            "FIN_REQUIRE_GPU=1 but no adapter: {}",
            run.stdout
        );
        eprintln!("SKIPPED rendering: no GPU adapter here (set FIN_REQUIRE_GPU=1 to fail)");
        return None;
    }
    Some(ok(run))
}

#[test]
fn a_default_look_on_a_4k_timeline_fits_both_caps_keeping_the_aspect() {
    let env = vec![("FIN_GPU".to_string(), OsString::from("software"))];
    let Some(server) = Server::start_with("look_fit", env, None) else {
        return;
    };
    let (sd, root) = (&server.sd, &server.root);
    ok(fin(
        sd,
        root,
        &["project", "create", "film", "--name", "Film"],
    ));
    let dir = root.join("film");
    ok(fin(
        sd,
        &dir,
        &["timeline", "set", "tl1", "resolution", "3840x2160"],
    ));

    let Some(doc) = rendered(fin(sd, &dir, &["look", "--at", "0"])) else {
        return;
    };
    let frame = &doc["stills"][0];
    assert_eq!(
        (&frame["width"], &frame["height"]),
        (&1500.into(), &844.into()),
        "{doc}"
    );
    // The file agrees (IHDR), and the opaque frame is RGB (colour type 2).
    let file = frame["path"].as_str().expect("a path");
    let png = std::fs::read(dir.join(file)).expect("the frame's file");
    assert_eq!(&png[12..16], b"IHDR");
    let ihdr = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    assert_eq!((ihdr(16), ihdr(20), png[24], png[25]), (1500, 844, 8, 2));

    // `--no-wait` submits the same fitted size: the job's frames are 1500x844 too.
    let job = ok(fin(sd, &dir, &["look", "--at", "0", "--no-wait"]));
    let id = job["job"].as_str().expect("a job id").to_string();
    let waited = ok(fin(sd, &dir, &["wait", &id]));
    let frame = &waited["jobs"][0]["result"]["frames"][0];
    assert_eq!(
        (&frame["width"], &frame["height"]),
        (&1500.into(), &844.into()),
        "{waited}"
    );

    let doc = ok(fin(sd, &dir, &["look", "--at", "0", "--size", "64x36"]));
    let frame = &doc["stills"][0];
    assert_eq!(
        (&frame["width"], &frame["height"]),
        (&64.into(), &36.into()),
        "{doc}"
    );
}
