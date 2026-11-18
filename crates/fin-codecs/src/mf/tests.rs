//! Unit tests of `mf/mod.rs`: the CLSID and package classification, bounded availability.

use super::*;

fn id(hardware: bool, clsid: Option<windows::core::GUID>, package: Option<&str>) -> Identity {
    Identity {
        hardware,
        clsid,
        package: package.map(String::from),
    }
}

#[test]
fn only_microsofts_own_decoders_are_mf_ms() {
    // Microsoft's by CLSID, and Store packages Microsoft published.
    assert!(microsoft(&id(false, Some(CLSID_MSH264DecoderMFT), None)));
    assert!(microsoft(&id(
        false,
        None,
        Some("Microsoft.HEVCVideoExtension_8wekyb3d8bbwe")
    )));
    assert!(microsoft(&id(
        false,
        None,
        Some("Microsoft.AV1VideoExtension_8wekyb3d8bbwe")
    )));
    // A missing CLSID proves nothing: no package, or another publisher's, is refused.
    assert!(!microsoft(&id(false, None, None)));
    assert!(!microsoft(&id(
        false,
        None,
        Some("Contoso.HevcCodec_1a2b3c4d5e6f7")
    )));
    assert!(!microsoft(&id(
        false,
        None,
        Some("Contoso.Microsoft_8wekyb3d8bbwe.x")
    )));
    assert!(!microsoft(&id(
        false,
        None,
        Some("Microsoft.HEVCVideoExtension_aaaaaaaaaaaaa")
    )));
    // A codec pack's CLSID, and any hardware MFT (even one naming no vendor), are refused.
    let other = windows::core::GUID::from_u128(0x1234);
    assert!(!microsoft(&id(false, Some(other), None)));
    assert!(!microsoft(&id(true, Some(CLSID_MSH264DecoderMFT), None)));
    assert!(!microsoft(&id(true, None, None)));
}

#[test]
fn availability_checks_are_bounded() {
    assert_eq!(bounded("t quick".into(), || true), Some(true));
    // A check that stalls (a hung driver) answers nothing past the wait, not never.
    let t = std::time::Instant::now();
    let short = std::time::Duration::from_millis(200);
    let (release, held) = std::sync::mpsc::channel::<()>();
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let held = Arc::new(Mutex::new(held));
    let stall = || {
        let (started, held) = (started.clone(), held.clone());
        move || {
            started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = held.lock().unwrap().recv();
            true
        }
    };
    for _ in 0..3 {
        assert_eq!(bounded_for("t stall".into(), short, stall()), None);
    }
    assert!(t.elapsed() < short * 3 + std::time::Duration::from_secs(2));
    // Asked again while the first is still stuck: no second thread (one per check).
    assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 1);
    // Once it answers, the waiting caller gets it, and a later ask checks afresh.
    let late = release.clone();
    std::thread::spawn(move || {
        std::thread::sleep(short);
        late.send(()).unwrap();
    });
    assert_eq!(
        bounded_for("t stall".into(), AVAILABILITY_WAIT, stall()),
        Some(true)
    );
    assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 1);
    release.send(()).unwrap();
    let fresh = bounded_for("t stall".into(), AVAILABILITY_WAIT, stall());
    assert_eq!(
        (fresh, started.load(std::sync::atomic::Ordering::SeqCst)),
        (Some(true), 2)
    );
    // A check that has answered is gone before its answer is out: asked again at once, the
    // key checks afresh every time (never a finished check's answer).
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for i in 1..=500 {
        let r = runs.clone();
        let b = bounded("t again".into(), move || {
            r.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            true
        });
        assert_eq!(b, Some(true));
        assert_eq!(
            runs.load(std::sync::atomic::Ordering::SeqCst),
            i,
            "call {i}"
        );
    }
    // A check that panics answers "not available" and does not wedge its key.
    assert_eq!(
        bounded("t panic".into(), || -> bool { panic!("driver") }),
        Some(false)
    );
    assert_eq!(bounded("t panic".into(), || true), Some(true));
}
