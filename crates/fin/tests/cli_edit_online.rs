//! `fin` edit commands (plan 4C Task 23) committed through a real `finisherd`: linked audio,
//! composed splits and transitions, every structural group, refusals with their exit codes,
//! undo of a composed tx, `--idem-key` retries of composed commands, and image and graphic
//! inserts of probed image (PNG) and Lottie template (JSON and dotLottie) assets.

use crate::support;
use crate::tagged;

use std::path::PathBuf;

use serde_json::{Value, json};
use support::{Server, assert_error, fin, media, media_av, ok};
use tagged::Tag;

/// A server and a project `<root>/film` (rate 30, t1 video, t2 audio) holding `av.mp4`
/// (10 s, video and audio) as a1 and `v.mp4` (10 s, video only) as a2, with the project's
/// device tag (the assets are `a1_<tag>` and `a2_<tag>`).
fn project(test: &str) -> Option<(Server, PathBuf, Tag)> {
    let server = Server::start(test)?;
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    media_av(&dir.join("av.mp4"), 10);
    media(&dir.join("v.mp4"), 10);
    let added: Vec<Value> = ["av.mp4", "v.mp4"]
        .into_iter()
        .map(|f| ok(fin(&server.sd, &dir, &["asset", "add", f])))
        .collect();
    let tag = Tag::of(&added[0]["bindings"]["$asset"]);
    Some((server, dir, tag))
}

#[test]
fn linked_audio_split_and_transition_commit() {
    let Some((server, dir, tag)) = project("linked_audio_split_and_transition_commit") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    let first = run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        &id("a1"),
        "--dur",
        "4s",
    ]);
    assert_eq!(first["rev"], 3);
    assert_eq!(
        first["bindings"],
        json!({ "$clip": id("c1"), "$audio": id("c2"), "$link": id("lk1") })
    );
    assert_eq!(
        first["resolved"]["audio"],
        json!({ "track": "t2", "id": "$audio" })
    );
    let second = run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        &id("a1"),
        "--in",
        "4s",
        "--dur",
        "3s",
    ]);
    assert_eq!(
        second["bindings"],
        json!({ "$clip": id("c3"), "$audio": id("c4"), "$link": id("lk2") })
    );
    assert_eq!(second["resolved"]["at"], "4", "echoed from the commit");

    // A split cuts both legs and links the right parts.
    let split = run(&["item", "split", &id("c3"), "--at", "5s"]);
    assert_eq!(
        split["bindings"],
        json!({ "$split": id("c5"), "$split2": id("c6"), "$link": id("lk3") })
    );

    // A transition at the cut, and a crossfade at the linked audio's cut.
    let t = run(&[
        "transition",
        "set",
        "--between",
        &id("c1"),
        &id("c3"),
        "--dur",
        "1s",
    ]);
    assert_eq!(
        t["bindings"],
        json!({ "$transition": id("tr1"), "$transition2": id("tr2") })
    );
    assert_eq!(
        t["resolved"]["transitions"][1]["between"],
        json!([id("c2"), id("c4")])
    );
    // Setting it again updates both.
    let again = run(&[
        "transition",
        "set",
        "--between",
        &id("c1"),
        &id("c3"),
        "--dur",
        "f20",
        "--curve",
        "equalPower",
    ]);
    assert_eq!(again["bindings"], json!({}));
    assert_eq!(again["resolved"]["transitions"][0]["updated"], true);
    run(&["transition", "remove", &id("tr2")]);

    // An overwrite inside an item splits it first.
    let ow = run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "1s",
        "--asset",
        &id("a2"),
        "--dur",
        "1s",
        "--mode",
        "overwrite",
    ]);
    assert_eq!(
        ow["bindings"],
        json!({ "$split": id("c7"), "$clip": id("c8") })
    );
    assert_eq!(ow["resolved"]["splits"][0]["item"], id("c1"));

    // Undo takes the whole composed tx back.
    let undone = ok(fin(&server.sd, &dir, &["undo"]));
    let view = ok(fin(&server.sd, &dir, &["view", "--track", "t1"]));
    let items = support::view_items(&view);
    let ids: Vec<&str> = items.iter().map(|(id, _, _)| id.as_str()).collect();
    assert!(
        !ids.contains(&id("c7").as_str()) && !ids.contains(&id("c8").as_str()),
        "{ids:?} after {undone}"
    );
}

#[test]
fn item_commands_commit_with_echoes() {
    let Some((server, dir, tag)) = project("item_commands_commit_with_echoes") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        &id("a1"),
        "--dur",
        "4s",
    ]);
    run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--asset",
        &id("a1"),
        "--in",
        "4s",
        "--dur",
        "4s",
    ]);
    let trimmed = run(&["item", "trim", &id("c3"), "--end", "-1s"]);
    assert_eq!(trimmed["resolved"]["edgePosition"], "7");
    assert_eq!(trimmed["resolved"]["items"], json!([id("c3"), id("c4")]));
    let rolled = run(&["item", "trim", &id("c1"), "--end", "+1s", "--mode", "roll"]);
    assert_eq!(rolled["resolved"]["edgePosition"], "5");
    let slipped = run(&["item", "slip", &id("c3"), "-1s"]);
    assert_eq!(slipped["resolved"]["sourceIn"], "4");
    let moved = run(&["item", "move", &id("c3"), "--to", "20s"]);
    assert_eq!(moved["resolved"]["mode"], "ripple");
    run(&["item", "unlink", &id("lk1")]);
    let linked = run(&["item", "link", &id("c1"), &id("c2")]);
    assert_eq!(linked["bindings"], json!({ "$link": id("lk3") }));
    let deleted = run(&["item", "delete", &id("c1"), "--mode", "lift"]);
    assert_eq!(deleted["resolved"]["items"], json!([id("c1"), id("c2")]));

    // Refusals keep their exit codes and say what to run.
    let roll = fin(
        &server.sd,
        &dir,
        &["item", "trim", &id("c3"), "--end", "+1s", "--mode", "roll"],
    );
    assert_error(&roll, 3, "NOT_ADJACENT");
    let none = fin(
        &server.sd,
        &dir,
        &[
            "clip",
            "insert",
            "--track",
            "t2",
            "--at",
            "1s",
            "--asset",
            &id("a2"),
            "--dur",
            "1s",
        ],
    );
    assert_error(&none, 3, "TRACK_KIND_MISMATCH");
}

#[test]
fn linked_legs_meeting_on_one_track_is_refused() {
    let Some((server, dir, tag)) = project("linked_legs_meeting_on_one_track_is_refused") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    run(&["track", "add", "--kind", "video"]);
    run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        &id("a2"),
        "--dur",
        "2s",
    ]);
    run(&[
        "clip",
        "insert",
        "--track",
        &id("t3"),
        "--at",
        "0",
        "--asset",
        &id("a2"),
        "--dur",
        "2s",
    ]);
    run(&["item", "link", &id("c1"), &id("c2")]);
    let r = fin(
        &server.sd,
        &dir,
        &[
            "item",
            "move",
            &id("c1"),
            "--to",
            "5s",
            "--track",
            &id("t3"),
        ],
    );
    assert_error(&r, 3, "LINK_LEGS_OVERLAP");
    assert!(
        r.json["error"]["fix"]
            .as_str()
            .unwrap()
            .contains("fin item unlink")
    );
}

#[test]
fn structure_commands_commit() {
    let Some((server, dir, tag)) = project("structure_commands_commit") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    let added = run(&["track", "add", "--kind", "audio", "--name", "Music"]);
    assert_eq!(added["bindings"], json!({ "$track": id("t3") }));
    assert_eq!(
        run(&["track", "set", &id("t3"), "gain", "-3dB"])["resolved"]["value"],
        -3.0
    );
    run(&["track", "set", &id("t3"), "gain", "--reset"]);
    run(&["track", "move", &id("t3"), "--index", "0"]);
    run(&[
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        &id("a2"),
        "--dur",
        "1s",
    ]);
    assert_error(
        &fin(&server.sd, &dir, &["track", "remove", "t1"]),
        3,
        "TRACK_NOT_EMPTY",
    );
    run(&["track", "remove", &id("t3")]);

    let tl = run(&[
        "timeline",
        "add",
        "--name",
        "Square",
        "--resolution",
        "1080x1080",
    ]);
    assert_eq!(tl["bindings"], json!({ "$timeline": id("tl2") }));
    run(&["timeline", "set", &id("tl2"), "rate", "25"]);
    let m = run(&[
        "--timeline",
        &id("tl2"),
        "marker",
        "add",
        "--at",
        "f50",
        "--label",
        "drop",
    ]);
    assert_eq!(
        (m["bindings"].clone(), m["resolved"]["at"].clone()),
        (json!({ "$marker": id("m1") }), json!("2"))
    );
    run(&["marker", "set", &id("m1"), "color", "#0f0"]);
    run(&["marker", "remove", &id("m1")]);
    run(&["timeline", "remove", &id("tl2")]);
    assert_error(
        &fin(&server.sd, &dir, &["timeline", "set", "tl1", "rate", "25"]),
        3,
        "TIMELINE_NOT_EMPTY",
    );

    assert_eq!(
        run(&["bin", "add", "--name", "Footage"])["bindings"],
        json!({ "$bin": id("b1") })
    );
    run(&["bin", "add", "--name", "Sub", "--parent", &id("b1")]);
    run(&["asset", "move", &id("a1"), "--bin", &id("b2")]);
    assert_error(
        &fin(&server.sd, &dir, &["bin", "remove", &id("b2")]),
        3,
        "BIN_NOT_EMPTY",
    );
    assert_error(
        &fin(
            &server.sd,
            &dir,
            &["bin", "move", &id("b1"), "--parent", &id("b2")],
        ),
        3,
        "BIN_CYCLE",
    );
    run(&["asset", "move", &id("a1")]);
    run(&["bin", "move", &id("b2")]);
    run(&["bin", "remove", &id("b2")]);
    let used = fin(&server.sd, &dir, &["asset", "remove", &id("a2")]);
    assert_error(&used, 3, "ASSET_IN_USE");
    assert_eq!(used.json["error"]["details"]["items"], json!([id("c1")]));
    run(&["asset", "remove", &id("a1")]);
    let status = run(&["status"]);
    assert_eq!(status["assets"], json!([id("a2")]));
}

#[test]
fn composed_retry_with_idem_key_is_answered_once() {
    let Some((server, dir, tag)) = project("composed_retry_with_idem_key_is_answered_once") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let args = [
        "clip",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        &id("a1"),
        "--dur",
        "2s",
        "--idem-key",
        "k1",
    ];
    let first = ok(fin(&server.sd, &dir, &args));
    let again = ok(fin(&server.sd, &dir, &args));
    assert_eq!(first, again);
    assert_eq!(
        first["bindings"],
        json!({ "$clip": id("c1"), "$audio": id("c2"), "$link": id("lk1") })
    );
    // The same key with other args (here: no audio) is another command.
    let mut other: Vec<&str> = args.to_vec();
    other.push("--no-audio");
    assert_error(&fin(&server.sd, &dir, &other), 3, "IDEM_KEY_REUSED");
    let status: Value = ok(fin(&server.sd, &dir, &["status"]));
    assert_eq!(status["rev"], 3);
    // A retry whose command no longer plans against the new state (lk1 is gone after the
    // first unlink) is answered from the log, not refused.
    let unlink = ["item", "unlink", &id("lk1"), "--idem-key", "k2"];
    let first = ok(fin(&server.sd, &dir, &unlink));
    let again = ok(fin(&server.sd, &dir, &unlink));
    assert_eq!(first["rev"], again["rev"]);
    assert_eq!(first["txId"], again["txId"]);
    // Without a key it is refused as before.
    assert_error(
        &fin(&server.sd, &dir, &["item", "unlink", &id("lk1")]),
        3,
        "NOT_FOUND",
    );
}

/// Image and graphic inserts of probed assets, a slide between them, an NTSC timeline (its
/// decimal rate read as `30000/1001`) and a marker on it, all committed.
#[test]
fn media_slide_timeline_and_marker_commit() {
    let Some((server, dir, tag)) = project("media_slide_timeline_and_marker_commit") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    fin_probe::fixtures::write_png(&dir.join("logo.png"), 64, 36);
    let lottie = fin_probe::fixtures::sample_lottie();
    fin_probe::fixtures::write_dotlottie(&dir.join("title.lottie"), &lottie, true);
    assert_eq!(
        run(&["asset", "add", "logo.png"])["bindings"],
        json!({ "$asset": id("a3") })
    );
    assert_eq!(
        run(&["asset", "add", "title.lottie"])["bindings"],
        json!({ "$asset": id("a4") })
    );
    run(&["track", "add", "--kind", "video"]);

    let img = run(&[
        "image",
        "insert",
        "--track",
        &id("t3"),
        "--at",
        "0",
        "--asset",
        &id("a3"),
        "--dur",
        "2s",
    ]);
    assert_eq!(img["bindings"], json!({ "$image": id("img1") }));
    assert_eq!(
        (
            img["resolved"]["at"].clone(),
            img["resolved"]["duration"].clone()
        ),
        (json!("0"), json!("2"))
    );
    let g = run(&[
        "graphic",
        "insert",
        "--track",
        &id("t3"),
        "--at",
        "end",
        "--template",
        &id("a4"),
        "--slot",
        "title=Hi",
        "--slot",
        "accent=#F80",
    ]);
    assert_eq!(g["bindings"], json!({ "$graphic": id("g1") }));
    assert_eq!(g["resolved"]["at"], "2");
    assert_eq!(g["resolved"]["duration"], "3", "the template's length");
    assert_eq!(
        g["resolved"]["slots"],
        json!({ "title": "Hi", "accent": "#ff8800" })
    );

    // A slide moves img1 later, taking the time from g1's head.
    let slid = run(&["item", "slide", &id("img1"), "+1s"]);
    assert_eq!(slid["resolved"]["start"], "1");
    let view = run(&["view", "--track", &id("t3")]);
    let items = support::view_items(&view);
    let starts: Vec<(&str, &str)> = items
        .iter()
        .map(|(id, start, _)| (id.as_str(), start.as_str()))
        .collect();
    let (img1, g1) = (id("img1"), id("g1"));
    assert_eq!(
        starts,
        [(img1.as_str(), "00:01.0"), (g1.as_str(), "00:03.0")],
        "{view}"
    );
    assert_error(
        &fin(&server.sd, &dir, &["item", "slide", &id("img1"), "-2s"]),
        3,
        "INVALID_RANGE",
    );

    // An NTSC timeline, by decimal, and a marker on it at frame 30.
    let tl = run(&["timeline", "add", "--name", "Ntsc", "--rate", "29.97"]);
    assert_eq!(
        (tl["bindings"].clone(), tl["resolved"]["rate"].clone()),
        (json!({ "$timeline": id("tl2") }), json!("30000/1001"))
    );
    let set = run(&["timeline", "set", &id("tl2"), "rate", "23.976"]);
    assert_eq!(set["resolved"]["value"], "24000/1001");
    let m = run(&[
        "--timeline",
        &id("tl2"),
        "marker",
        "add",
        "--at",
        "f24",
        "--label",
        "one",
    ]);
    assert_eq!(
        (m["bindings"].clone(), m["resolved"]["at"].clone()),
        (json!({ "$marker": id("m1") }), json!("1001/1000"))
    );
    assert_eq!(m["resolved"]["timeline"], id("tl2"));
}

#[test]
fn image_and_graphic_inserts_commit() {
    let Some((server, dir, tag)) = project("image_and_graphic_inserts_commit") else {
        return;
    };
    let id = |base: &str| tag.id(base);
    let run = |args: &[&str]| ok(fin(&server.sd, &dir, args));
    fin_probe::fixtures::write_png(&dir.join("logo.png"), 640, 360);
    fin_probe::fixtures::write_dotlottie(
        &dir.join("title.lottie"),
        &fin_probe::fixtures::sample_lottie(),
        true,
    );
    assert_eq!(
        run(&["asset", "add", "logo.png"])["resolved"]["kind"],
        "image"
    );
    assert_eq!(
        run(&["asset", "add", "title.lottie"])["resolved"]["kind"],
        "lottieTemplate"
    );
    let img = run(&[
        "image",
        "insert",
        "--track",
        "t1",
        "--at",
        "0",
        "--asset",
        &id("a3"),
        "--dur",
        "2s",
    ]);
    assert_eq!(img["bindings"], json!({ "$image": id("img1") }));
    let g = run(&[
        "graphic",
        "insert",
        "--track",
        "t1",
        "--at",
        "end",
        "--template",
        &id("a4"),
        "--slot",
        "title=Hi",
        "--slot",
        "accent=#F80",
    ]);
    assert_eq!(g["bindings"], json!({ "$graphic": id("g1") }));
    assert_eq!(g["resolved"]["at"], "2");
    assert_eq!(g["resolved"]["duration"], "3", "the template's duration");
    assert_eq!(
        g["resolved"]["slots"],
        json!({ "title": "Hi", "accent": "#ff8800" })
    );
    let view = run(&["view", "--track", "t1"]);
    let listed = support::view_items(&view);
    let items: Vec<(&str, &str)> = listed
        .iter()
        .map(|(id, start, _)| (id.as_str(), start.as_str()))
        .collect();
    let (img1, g1) = (id("img1"), id("g1"));
    assert_eq!(
        items,
        [(img1.as_str(), "00:00.0"), (g1.as_str(), "00:02.0")],
        "{view}"
    );
    // Refusals from the live head: a slot the template lacks, a media asset as a template.
    assert_error(
        &fin(
            &server.sd,
            &dir,
            &[
                "graphic",
                "insert",
                "--track",
                "t1",
                "--at",
                "end",
                "--template",
                &id("a4"),
                "--slot",
                "nope=1",
            ],
        ),
        3,
        "SLOT_UNKNOWN",
    );
    assert_error(
        &fin(
            &server.sd,
            &dir,
            &[
                "graphic",
                "insert",
                "--track",
                "t1",
                "--at",
                "end",
                "--template",
                &id("a3"),
            ],
        ),
        3,
        "INVALID_OP",
    );
    // Undo takes the graphic back.
    run(&["undo"]);
    let view = run(&["view", "--track", "t1"]);
    assert_eq!(support::view_items(&view).len(), 1, "{view}");
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
