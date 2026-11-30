//! `media.templateCheck` v1 (6D Decisions 17 and 27) in a real `fin-workers media` process: a
//! cold worker reads the dotLottie in `in/template.lottie` with fin-probe's bounded reader,
//! loads it in thorvg and draws the first, middle and last frames and one with every slot set to
//! a value other than its default, at 256 px on the longer side, and answers `{frames: 4,
//! millis}`; a template thorvg refuses is the job's `TEMPLATE_INVALID {reason: loadFailed}`; a
//! warm worker refuses the kind; the worker exits after its one job (the throwaway worker of
//! spec §11.1). With `test-hooks`, a marker in the template's JSON makes the check crash or hang,
//! the ends finisherd maps to `TEMPLATE_INVALID {reason: crashed|hung}`.
// Tests build fixtures by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod support;

use fin_jobs::HostMsg;
use fin_media::jobs::{TEMPLATE_CHECK_INPUT, TEMPLATE_STACK, TemplateCheckResult};
use serde_json::{Value, json};
use support::{Job, Proc, no_calls, spawn_with};

/// A 100 × 100 square at `(cx, cy)`; `extra` is spliced into its fill colour's property.
fn square(cx: u32, cy: u32, extra: &str) -> Value {
    let text = format!(
        r#"{{"ty":4,"ip":0,"op":30,"st":0,"sr":1,
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[{cx},{cy},0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "shapes":[{{"ty":"gr","it":[
            {{"ty":"rc","d":1,"p":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":20}}}},
            {{"ty":"fl","c":{{"a":0,"k":[1,0,0,1]{extra}}},"o":{{"a":0,"k":100}},"r":1}},
            {{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},
              "r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}]}}]}}"#
    );
    serde_json::from_str(&text).unwrap()
}

/// A 300 × 100, 30-frame template with a colour slot (`fill`) and, with `slots`, the slot kinds
/// fin-probe's sample declares: a text slot, an image slot and a number slot. `name` is the
/// template's `nm` (the test hooks read their marker there).
fn template(name: &str, slots: bool) -> Value {
    let mut t = json!({
        "v": "5.7.0", "nm": name, "fr": 30, "ip": 0, "op": 30, "w": 300, "h": 100, "assets": [],
        "slots": { "fill": { "p": { "a": 0, "k": [1, 0, 0] } } },
        "layers": [square(60, 50, r#","sid":"fill""#), square(230, 50, "")],
    });
    if slots {
        let sample = fin_probe::fixtures::sample_lottie();
        for (k, v) in sample["slots"].as_object().unwrap() {
            t["slots"][k] = v.clone();
        }
        t["fonts"] = sample["fonts"].clone();
    }
    t
}

fn start(p: &mut Proc, animation: &Value) -> Job {
    let job = Job::new();
    fin_probe::fixtures::write_dotlottie(&job.path(TEMPLATE_CHECK_INPUT), animation, true);
    p.hello();
    let start = job.start(
        "media.templateCheck",
        json!({ "asset": "a1", "fingerprint": "fp2:x", "blake3": blake3_of(&job, TEMPLATE_CHECK_INPUT) }),
        &[TEMPLATE_CHECK_INPUT],
    );
    p.send(&HostMsg::Start(start));
    job
}

/// The BLAKE3 (hex) of the job's input `file`: the params' key (6D Decision 29).
fn blake3_of(job: &Job, file: &str) -> String {
    blake3::hash(&std::fs::read(job.path(file)).unwrap())
        .to_hex()
        .to_string()
}

fn cold() -> Proc {
    spawn_with(&["media"], &[])
}

#[test]
fn check_renders_four_frames() {
    for slots in [false, true] {
        let mut p = cold();
        let _job = start(&mut p, &template("ok", slots));
        let run = p.drive(no_calls);
        let r: TemplateCheckResult = serde_json::from_value(run.result().clone()).unwrap();
        assert_eq!(r.frames, 4, "slots: {slots}");
        assert!(r.millis < 15_000, "{}", r.millis);
        if cfg!(unix) {
            assert!(r.peak_rss_bytes.expect("a peak on unix") > 1 << 20);
        }
        assert!(p.wait().success());
    }
}

/// The verdict's key names the thorvg linked (`TEMPLATE_STACK`, read by fin-node, which links
/// no thorvg).
#[test]
fn the_stack_names_the_thorvg_linked() {
    assert_eq!(
        TEMPLATE_STACK,
        format!("thorvg {}", fin_graphics::lottie::THORVG_VERSION)
    );
}

#[test]
fn worker_not_reused() {
    let mut p = cold();
    let job = start(&mut p, &template("ok", false));
    let run = p.drive(no_calls);
    assert_eq!(run.result()["frames"], 4);
    // The pass names the bytes it checked (the params' BLAKE3).
    assert_eq!(
        run.result()["blake3"],
        blake3_of(&job, TEMPLATE_CHECK_INPUT).as_str()
    );
    // A cold worker serves one job and exits on its own.
    assert!(p.wait().success());
    // A warm one refuses the kind: no check ever shares a process.
    let mut p = spawn_with(&["media", "--warm"], &[]);
    let _job = start(&mut p, &template("ok", false));
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_KIND_UNKNOWN", "{:?}", run.error());
}

/// Slots the template declares but no layer binds (fin-probe's sample: four slots, no layers)
/// take no value in thorvg, so the check skips them and passes; a template with a bound slot
/// beside unbound ones still draws its fourth frame through the bound one.
#[test]
fn unbound_slots_are_skipped() {
    let mut mixed = template("ok", false);
    mixed["slots"]["unused"] = json!({ "p": { "a": 0, "k": 40 } });
    for animation in [fin_probe::fixtures::sample_lottie(), mixed] {
        let mut p = cold();
        let _job = start(&mut p, &animation);
        let run = p.drive(no_calls);
        let r: TemplateCheckResult = serde_json::from_value(run.result().clone()).unwrap();
        assert_eq!(r.frames, 4);
        assert!(p.wait().success());
    }
}

/// Thousands of declared slots nothing uses: the check passes in one pass over the template
/// (no slot document per slot), well inside its 15 s.
#[test]
fn many_unused_slots_stay_fast() {
    let mut t = template("ok", false);
    for i in 0..20_000 {
        t["slots"][format!("s{i}")] = json!({ "p": { "a": 0, "k": 40 } });
    }
    let mut p = cold();
    let _job = start(&mut p, &t);
    let run = p.drive(no_calls);
    let r: TemplateCheckResult = serde_json::from_value(run.result().clone()).unwrap();
    assert_eq!(r.frames, 4);
    assert!(p.wait().success());
}

/// #239: a `sid` on a property inside an object thorvg 1.1.3 skips unparsed (a Twist `tw` or
/// Merge Paths `mm` modifier, a shape type it does not know) counts as bound
/// (`Prepared::bound`) but registers no slot, so thorvg refuses a document of it alone: a look
/// whose plan sets only it fails. The check sets each bound slot alone before them all, so the
/// template fails here, `TEMPLATE_INVALID {reason: slots, slot}`, whether that slot is its only
/// one or sits beside a slot thorvg takes (which, set together, hides the refusal); and whatever
/// the form of the slot's number: bare, a one-number array, or a keyframe's `s` (both arrays).
#[test]
fn a_slot_thorvg_skips_fails_the_check() {
    let skipped = [
        json!({ "ty": "tw", "a": { "a": 0, "k": 10, "sid": "ghost" }, "c": { "a": 0, "k": [0, 0] } }),
        json!({ "ty": "mm", "mm": 1, "o": { "a": 0, "k": 50, "sid": "ghost" } }),
        json!({ "ty": "xx", "v": { "a": 0, "k": 3, "sid": "ghost" } }),
    ];
    let ghosts = [
        json!({ "p": { "a": 0, "k": 1 } }),
        json!({ "p": { "a": 0, "k": [1] } }),
        json!({ "p": { "a": 1, "k": [{ "t": 0, "s": [1] }, { "t": 10, "s": [3] }] } }),
    ];
    for (object, ghost) in skipped
        .iter()
        .flat_map(|o| ghosts.iter().map(move |g| (o, g)))
    {
        for beside in [false, true] {
            let mut t = template("ok", false);
            if !beside {
                t["layers"][0] = square(60, 50, "");
                t["slots"] = json!({});
            }
            t["layers"][0]["shapes"][0]["it"]
                .as_array_mut()
                .unwrap()
                .insert(0, object.clone());
            t["slots"]["ghost"] = ghost.clone();
            let bytes = serde_json::to_vec(&t).unwrap();
            let bound = fin_graphics::lottie::prepare(&bytes).unwrap().bound;
            let want: &[&str] = if beside {
                &["fill", "ghost"]
            } else {
                &["ghost"]
            };
            assert_eq!(bound.iter().map(String::as_str).collect::<Vec<_>>(), want);
            let mut p = cold();
            let _job = start(&mut p, &t);
            let run = p.drive(no_calls);
            let e = run.error();
            let what = format!("{} {ghost} beside: {beside}: {e:?}", object["ty"]);
            assert_eq!(e.code, "TEMPLATE_INVALID", "{what}");
            assert_eq!(e.details["reason"], "slots", "{what}");
            assert_eq!(e.details["slot"], "ghost", "{what}");
            assert!(p.wait().success(), "{what}");
        }
    }
}

/// Every bound slot set alone (#239) in a real worker: 2,000 layers, each fill its own slot.
/// The check's cost is measured where it is made, not timed here (#1019: a loaded host took
/// 13.7 s): `media::template_check`'s unit tests count one slot document per bound slot.
#[test]
fn many_bound_slots_pass_the_check() {
    let mut t = template("ok", false);
    let layers: Vec<Value> = (0..2_000)
        .map(|i| square(60, 50, &format!(r#","sid":"s{i}""#)))
        .collect();
    t["layers"] = Value::Array(layers);
    for i in 0..2_000 {
        t["slots"][format!("s{i}")] = json!({ "p": { "a": 0, "k": [1, 0, 0] } });
    }
    let mut p = cold();
    let _job = start(&mut p, &t);
    let run = p.drive(no_calls);
    let r: TemplateCheckResult = serde_json::from_value(run.result().clone()).unwrap();
    assert_eq!(r.frames, 4);
    assert!(p.wait().success());
}

/// 6D Task 24 review O5: thorvg 1.1.3 parses no slot of a 3D orientation (`ks.or` of a `ddd`
/// layer, a `Scalar3`; `LottieParser::parse(LottieSlot*)` dereferences the property it never
/// made), so applying the template's own value for one at load crashes it. No test hook: the
/// real template ends the throwaway worker, which finisherd maps to `TEMPLATE_INVALID {reason:
/// crashed}`. On macOS (Apple silicon, Apple clang) the worker sees the slot refused instead
/// (thorvg's result 1, #264) and answers `TEMPLATE_INVALID {reason: slots}`: it fails either way.
#[cfg(unix)]
#[test]
fn a_3d_orientation_slot_crashes_the_check() {
    use std::os::unix::process::ExitStatusExt;
    use support::End;
    let mut t = template("ok", false);
    t["ddd"] = json!(1);
    t["layers"][1]["ddd"] = json!(1);
    t["layers"][1]["ks"]["or"] = json!({ "a": 0, "k": [0, 0, 0], "sid": "orient" });
    t["slots"]["orient"] = json!({ "p": { "a": 0, "k": [10, 20, 30] } });
    let mut p = cold();
    let _job = start(&mut p, &t);
    match p.drive(no_calls).end {
        End::Died(status) => assert!(status.signal().is_some(), "{status:?}"),
        End::Error(e) if cfg!(target_os = "macos") => {
            assert_eq!(e.code, "TEMPLATE_INVALID", "{e:?}");
            assert_eq!(
                (&e.details["reason"], &e.details["slot"]),
                (&json!("slots"), &json!("orient")),
                "{e:?}"
            );
            assert!(p.wait().success(), "and the worker exits cleanly");
        }
        end => panic!("a crash, got {end:?}"),
    }
}

#[test]
fn a_template_thorvg_refuses_is_template_invalid() {
    // Frames outside the shim's bounds (op ≤ ip): thorvg's load refuses it.
    let mut bad = template("ok", false);
    bad["op"] = json!(0);
    let mut p = cold();
    let _job = start(&mut p, &bad);
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "TEMPLATE_INVALID", "{:?}", run.error());
    assert_eq!(run.error().details["reason"], "loadFailed");
}

#[test]
fn a_file_that_is_no_dotlottie_is_template_invalid() {
    let mut p = cold();
    let job = Job::new();
    std::fs::write(job.path(TEMPLATE_CHECK_INPUT), b"PK\x03\x04 not a zip").unwrap();
    p.hello();
    let start = job.start(
        "media.templateCheck",
        json!({ "fingerprint": "fp2:x", "blake3": blake3_of(&job, TEMPLATE_CHECK_INPUT) }),
        &[TEMPLATE_CHECK_INPUT],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "TEMPLATE_INVALID", "{:?}", run.error());
    assert_eq!(run.error().details["reason"], "loadFailed");
}

/// The params name the bytes' BLAKE3 (6D Decision 29): other bytes are refused, never loaded.
#[test]
fn other_bytes_than_the_params_blake3_are_refused() {
    let mut p = cold();
    let job = Job::new();
    fin_probe::fixtures::write_dotlottie(
        &job.path(TEMPLATE_CHECK_INPUT),
        &template("ok", false),
        true,
    );
    p.hello();
    let other = blake3::hash(b"other").to_hex().to_string();
    let start = job.start(
        "media.templateCheck",
        json!({ "fingerprint": "fp2:x", "blake3": other }),
        &[TEMPLATE_CHECK_INPUT],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_INPUT_INVALID", "{:?}", run.error());
    assert_eq!(run.error().details["expected"], other);
}

#[cfg(all(unix, feature = "test-hooks"))]
mod hooks {
    use std::os::unix::process::ExitStatusExt;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn crash_marker_aborts() {
        let mut p = cold();
        let _job = start(&mut p, &template("fin-test:templateCheck:crash", true));
        let status = p.wait();
        assert_eq!(status.signal(), Some(libc::SIGABRT), "{status:?}");
    }

    #[test]
    fn hang_marker_never_answers() {
        let mut p = cold();
        let _job = start(&mut p, &template("fin-test:templateCheck:hang", true));
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            assert!(p.try_wait().is_none(), "the hung check exited");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The check's address space is bounded as the SVG check's is: an allocation past it
    /// aborts (finisherd: `TEMPLATE_INVALID {reason: memory}`).
    #[cfg(target_os = "linux")]
    #[test]
    fn an_allocation_past_the_address_space_limit_aborts() {
        let mut p = cold();
        let _job = start(&mut p, &template("fin-test:templateCheck:burst", true));
        let status = p.wait();
        assert_eq!(status.signal(), Some(libc::SIGABRT), "{status:?}");
    }
}
