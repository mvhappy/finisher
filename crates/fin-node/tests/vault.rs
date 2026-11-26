//! The vault (5B Task 2, Decisions 4–6): the file store's privacy and wrapping, the keychain
//! choice that never prompts, the identity key and its pin. The crate is a napi `cdylib`, so
//! this includes the napi-free modules by path. Keychain round trips run only with
//! `FIN_TEST_KEYCHAIN=1` (they touch the real OS keychain).

#![allow(dead_code)]
// A temporary server data's `secrets/` folder, never a library path.
#![allow(clippy::disallowed_methods)]

#[path = "../src/vault/file.rs"]
mod file;
#[path = "../src/identity.rs"]
mod identity;
#[path = "../src/vault/keychain.rs"]
mod keychain;

use std::sync::atomic::{AtomicUsize, Ordering};

use file::FileStore;
use keychain::{Choice, KcError, Keychain, Mode, Waited, choose};

const ENV: &str = "01envenvenvenvenvenvenvenv";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn code(e: fin_core::CoreError) -> String {
    e.code.to_string()
}

#[cfg(unix)]
#[test]
fn file_store_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    let store = FileStore::open(t.path(), ENV, None).unwrap();
    store.set("identity", b"value").unwrap();
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&t.path().join("secrets")), 0o700);
    assert_eq!(mode(&t.path().join("secrets/identity")), 0o600);
    // A loose mode is tightened at the next open and read.
    std::fs::set_permissions(
        t.path().join("secrets"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::fs::set_permissions(
        t.path().join("secrets/identity"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let store = FileStore::open(t.path(), ENV, None).unwrap();
    assert_eq!(
        store.get("identity").unwrap().as_deref(),
        Some(&b"value"[..])
    );
    assert_eq!(mode(&t.path().join("secrets")), 0o700);
    assert_eq!(mode(&t.path().join("secrets/identity")), 0o600);
    // A link in its place is refused, and no temp file is left behind.
    let other = tmp();
    let names: Vec<_> = std::fs::read_dir(t.path().join("secrets"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("identity")]);
    std::fs::remove_dir_all(t.path().join("secrets")).unwrap();
    std::os::unix::fs::symlink(other.path(), t.path().join("secrets")).unwrap();
    assert_eq!(
        code(FileStore::open(t.path(), ENV, None).err().unwrap()),
        "SECRET_STORE_UNSAFE"
    );
}

#[test]
fn names_are_closed() {
    let t = tmp();
    let store = FileStore::open(t.path(), ENV, None).unwrap();
    for bad in ["", "../x", "Identity", "a/b", &"x".repeat(65)] {
        assert_eq!(
            code(store.set(bad, b"v").unwrap_err()),
            "INVALID_REQUEST",
            "{bad}"
        );
    }
    assert_eq!(store.get("absent").unwrap(), None);
    assert!(!store.delete("absent").unwrap());
    store.set("secrets-dek", b"k").unwrap();
    assert!(store.delete("secrets-dek").unwrap());
    assert_eq!(store.get("secrets-dek").unwrap(), None);
}

#[test]
fn wrapped_file_store_round_trips() {
    let t = tmp();
    let key = [7u8; 32];
    let store = FileStore::open(t.path(), ENV, Some(key)).unwrap();
    assert!(store.wrapped());
    store.set("identity", b"a private key").unwrap();
    // The bytes on disk are not the value.
    let raw = std::fs::read(t.path().join("secrets/identity")).unwrap();
    assert!(!raw.windows(13).any(|w| w == b"a private key"));
    assert_eq!(
        FileStore::open(t.path(), ENV, Some(key))
            .unwrap()
            .get("identity")
            .unwrap()
            .as_deref(),
        Some(&b"a private key"[..])
    );
    // Two writes of one value differ (a fresh nonce each time).
    store.set("identity", b"a private key").unwrap();
    assert_ne!(
        std::fs::read(t.path().join("secrets/identity")).unwrap(),
        raw
    );
}

#[test]
fn wrapped_file_with_wrong_key_is_secrets_key_invalid() {
    let t = tmp();
    FileStore::open(t.path(), ENV, Some([1u8; 32]))
        .unwrap()
        .set("identity", b"v")
        .unwrap();
    let wrong = FileStore::open(t.path(), ENV, Some([2u8; 32])).unwrap();
    assert_eq!(
        code(wrong.get("identity").unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
    // Without a key at all, too.
    let none = FileStore::open(t.path(), ENV, None).unwrap();
    assert_eq!(
        code(none.get("identity").unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
}

#[test]
fn associated_data_binds_name_and_env() {
    let t = tmp();
    let key = [3u8; 32];
    FileStore::open(t.path(), ENV, Some(key))
        .unwrap()
        .set("identity", b"v")
        .unwrap();
    // Renamed: it does not open under another name.
    std::fs::copy(
        t.path().join("secrets/identity"),
        t.path().join("secrets/secrets-dek"),
    )
    .unwrap();
    let store = FileStore::open(t.path(), ENV, Some(key)).unwrap();
    assert_eq!(
        code(store.get("secrets-dek").unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
    // Moved to another environment's server data with the same key: it does not open either.
    let other = FileStore::open(t.path(), "01otherotherotherotherothe", Some(key)).unwrap();
    assert_eq!(
        code(other.get("identity").unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
    assert_eq!(store.get("identity").unwrap().as_deref(), Some(&b"v"[..]));
}

#[test]
fn plain_file_is_wrapped_once_a_key_is_set() {
    let t = tmp();
    FileStore::open(t.path(), ENV, None)
        .unwrap()
        .set("identity", b"plain value")
        .unwrap();
    let store = FileStore::open(t.path(), ENV, Some([4u8; 32])).unwrap();
    assert_eq!(
        store.get("identity").unwrap().as_deref(),
        Some(&b"plain value"[..])
    );
    let raw = std::fs::read(t.path().join("secrets/identity")).unwrap();
    assert!(!raw.windows(11).any(|w| w == b"plain value"));
    assert_eq!(
        store.get("identity").unwrap().as_deref(),
        Some(&b"plain value"[..])
    );
}

#[test]
fn key_file_is_32_bytes_of_base64url() {
    use base64::Engine as _;
    let t = tmp();
    let p = t.path().join("key");
    std::fs::write(
        &p,
        format!(
            "{}\n",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([9u8; 32])
        ),
    )
    .unwrap();
    assert_eq!(file::read_key_file(&p).unwrap(), [9u8; 32]);
    std::fs::write(
        &p,
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([9u8; 16]),
    )
    .unwrap();
    assert_eq!(
        code(file::read_key_file(&p).unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
    std::fs::write(&p, "not base64 at all!").unwrap();
    assert_eq!(
        code(file::read_key_file(&p).unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
    assert_eq!(
        code(file::read_key_file(&t.path().join("missing")).unwrap_err()),
        "SECRETS_KEY_INVALID"
    );
}

/// A keychain that answers `probe` with `answer` and counts every other call (none may happen
/// when it is not chosen: that is where a prompt would come from).
struct Fake {
    answer: Result<(), KcError>,
    calls: AtomicUsize,
}

impl Keychain for Fake {
    fn probe(&self) -> Result<(), KcError> {
        self.answer.clone()
    }
    fn get(&self, _: &str) -> Result<Option<Vec<u8>>, KcError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<(), KcError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<bool, KcError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(false)
    }
}

fn fake(answer: Result<(), KcError>) -> Fake {
    Fake {
        answer,
        calls: AtomicUsize::new(0),
    }
}

#[test]
fn locked_secret_service_falls_back_without_prompt() {
    let kc = fake(Err(KcError::Locked));
    assert_eq!(
        choose(Mode::Auto, &kc).unwrap(),
        Choice::File {
            reason: Some("keychainLocked")
        }
    );
    assert_eq!(kc.calls.load(Ordering::SeqCst), 0);
    let absent = fake(Err(KcError::Absent("no session bus".into())));
    assert_eq!(
        choose(Mode::Auto, &absent).unwrap(),
        Choice::File {
            reason: Some("keychainAbsent")
        }
    );
}

/// #76: a keychain call past its deadline is the Keychain's access dialog on macOS
/// (`keychainPrompt`, whose fix says to answer it), a backend that does not answer elsewhere
/// (`keychainAbsent`); a keychain that answers "absent" is `keychainAbsent` everywhere. The
/// deadline is injected (`within`): no real Keychain is asked.
#[test]
fn a_keychain_call_past_its_deadline_is_a_prompt_on_macos() {
    let short = std::time::Duration::from_millis(20);
    let waits = || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        Ok(())
    };
    let e = keychain::within(short, KcError::Prompt, waits).unwrap_err();
    assert_eq!(e.reason(), "keychainPrompt");
    let err = keychain::unavailable(&e);
    assert_eq!(err.code.to_string(), "SECRET_STORE_UNAVAILABLE");
    assert_eq!(err.details["reason"], "keychainPrompt");
    assert!(
        err.fix
            .as_deref()
            .unwrap()
            .starts_with("If a Keychain dialog is showing on this Mac, unlock or answer it"),
        "{err:?}"
    );
    // In time, the call's own answer stands: an absent keychain stays absent.
    let absent = keychain::within(short * 50, KcError::Prompt, || -> Result<(), KcError> {
        Err(KcError::Absent("no session bus".into()))
    });
    assert_eq!(absent.unwrap_err().reason(), "keychainAbsent");
    // What a real call past its deadline is on this platform.
    let past = keychain::timed_out();
    let want = if cfg!(target_os = "macos") {
        "keychainPrompt"
    } else {
        "keychainAbsent"
    };
    assert_eq!(past.reason(), want);
    // `auto` falls back with the reason; `keychain` mode fails with it.
    let kc = fake(Err(KcError::Prompt));
    assert_eq!(
        choose(Mode::Auto, &kc).unwrap(),
        Choice::File {
            reason: Some("keychainPrompt")
        }
    );
    let e = choose(Mode::Keychain, &kc).unwrap_err();
    assert_eq!(e.details["reason"], "keychainPrompt");
    assert!(
        keychain::unavailable(&KcError::Absent("x".into()))
            .fix
            .unwrap()
            .starts_with("Unlock")
    );
}

#[test]
fn keychain_error_falls_back() {
    let kc = fake(Err(KcError::Other("backend said no".into())));
    assert_eq!(
        choose(Mode::Auto, &kc).unwrap(),
        Choice::File {
            reason: Some("keychainError")
        }
    );
    // The backend's own words never reach the reason.
    assert_eq!(
        KcError::Other("secret detail".into()).reason(),
        "keychainError"
    );
    // `keychain` mode insists and fails instead; `file` never asks.
    assert_eq!(
        code(choose(Mode::Keychain, &kc).unwrap_err()),
        "SECRET_STORE_UNAVAILABLE"
    );
    assert_eq!(
        choose(Mode::File, &fake(Ok(()))).unwrap(),
        Choice::File { reason: None }
    );
    assert_eq!(choose(Mode::Auto, &fake(Ok(()))).unwrap(), Choice::Keychain);
    assert_eq!(code(Mode::parse("vault").unwrap_err()), "INVALID_REQUEST");
    assert_eq!(Mode::parse("").unwrap(), Mode::Auto);
}

#[test]
fn identity_key_persists() {
    let t = tmp();
    let store = FileStore::open(t.path(), ENV, None).unwrap();
    assert!(
        identity::load(|| store.get("identity"), None)
            .unwrap()
            .is_none()
    );
    let first = identity::generate().unwrap();
    assert!(first.created);
    assert_eq!(first.spki.len(), 43);
    assert!(first.pem.starts_with("-----BEGIN PRIVATE KEY-----\n"));
    store.set("identity", first.pem.as_bytes()).unwrap();
    let again = identity::load(|| store.get("identity"), Some(&first.spki))
        .unwrap()
        .unwrap();
    assert!(!again.created);
    assert_eq!(again.spki, first.spki);
    assert_eq!(again.pem, first.pem);
    assert_eq!(identity::spki_pin(&first.pem).unwrap(), first.spki);
    // Another key, another pin.
    assert_ne!(identity::generate().unwrap().spki, first.spki);
}

#[test]
fn identity_spki_mismatch_refuses_start() {
    let t = tmp();
    let store = FileStore::open(t.path(), ENV, None).unwrap();
    store
        .set("identity", identity::generate().unwrap().pem.as_bytes())
        .unwrap();
    let e = identity::load(|| store.get("identity"), Some(&"A".repeat(43))).unwrap_err();
    assert_eq!(e.code, "IDENTITY_MISMATCH");
    // The error never carries the key.
    let text = serde_json::to_string(&e).unwrap();
    assert!(!text.contains("PRIVATE KEY"));
    // A damaged key is its own error, not a mismatch.
    store.set("identity", b"not a key").unwrap();
    assert_eq!(
        identity::load(|| store.get("identity"), None)
            .unwrap_err()
            .code,
        "SECRET_CORRUPT"
    );
}

#[test]
fn wrapped_header_is_bound() {
    let t = tmp();
    let key = [5u8; 32];
    let store = FileStore::open(t.path(), ENV, Some(key)).unwrap();
    store.set("identity", b"v").unwrap();
    // Flipping the mode byte to plain makes the file damaged, never a plain value.
    let p = t.path().join("secrets/identity");
    let mut raw = std::fs::read(&p).unwrap();
    raw[9] = 0;
    std::fs::write(&p, &raw).unwrap();
    let got = store.get("identity").unwrap();
    assert_ne!(got.as_deref(), Some(&b"v"[..]));
}

#[test]
fn spki_is_the_p256_subject_public_key_info() {
    let pem = identity::generate_pem().unwrap();
    let spki = identity::spki_der(&pem).unwrap();
    // SEQUENCE (0x59 bytes): AlgorithmIdentifier {id-ecPublicKey, prime256v1}, BIT STRING of an uncompressed point.
    assert_eq!(spki.len(), 91);
    assert_eq!(&spki[..2], &[0x30, 0x59]);
    assert_eq!(spki[26], 0x04);
    assert_eq!(
        identity::pin_of_spki(&spki),
        identity::spki_pin(&pem).unwrap()
    );
    assert_eq!(
        identity::spki_pin("not a pem").unwrap_err().code,
        "SECRET_CORRUPT"
    );
}

#[test]
fn no_dbus_feature() {
    // `keyring`'s libdbus backends (AFL-2.1 OR GPL-2.0+) are never built, on any target.
    let out = std::process::Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "-p",
            "fin-node",
            "-e",
            "features",
            "--target",
            "all",
            "--prefix",
            "none",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8(out.stdout).unwrap();
    assert!(tree.contains("keyring"), "keyring is in the tree");
    for banned in ["dbus-secret-service", "libdbus-sys", "dbus v"] {
        assert!(!tree.contains(banned), "{banned} is in fin-node's tree");
    }
}

#[test]
#[ignore = "touches the OS keychain: run with FIN_TEST_KEYCHAIN=1 (5B Task 15)"]
fn keychain_round_trips() {
    if std::env::var("FIN_TEST_KEYCHAIN").as_deref() != Ok("1") {
        return;
    }
    let kc = keychain::os();
    kc.probe().expect("the keychain answers without a prompt");
    let account = keychain::account("01testtesttesttesttesttest", "round-trip");
    kc.set(&account, b"a value").unwrap();
    assert_eq!(kc.get(&account).unwrap().as_deref(), Some(&b"a value"[..]));
    assert!(kc.delete(&account).unwrap());
    assert_eq!(kc.get(&account).unwrap(), None);
}

/// #76: a call past its deadline is remembered, not lost: asking the same call again while it
/// waits starts nothing (no second dialog), and once it answers (here 5 s after it started, past
/// the 2 s deadline) the same call takes that answer, then is forgotten.
#[test]
fn a_late_answer_is_taken_without_a_second_call() {
    let slot = keychain::Remembered::new();
    slot.remember(true);
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let call = |slot: &keychain::Remembered| {
        let calls = calls.clone();
        slot.call(
            "get:env:identity",
            keychain::DEADLINE,
            KcError::Prompt,
            move || {
                calls.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_secs(5));
                Ok(Some(b"pem".to_vec()))
            },
        )
    };
    let t = std::time::Instant::now();
    assert_eq!(call(&slot).unwrap_err().reason(), "keychainPrompt");
    assert!(t.elapsed() < std::time::Duration::from_secs(3));
    // Still waiting: the same call again starts nothing.
    assert_eq!(call(&slot).unwrap_err().reason(), "keychainPrompt");
    let ms = std::time::Duration::from_millis;
    assert_eq!(slot.wait(ms(100)), Waited::Waiting);
    assert_eq!(slot.wait(ms(10_000)), Waited::Answered, "it answers");
    assert_eq!(
        slot.wait(ms(0)),
        Waited::Idle,
        "nothing waits once answered"
    );
    assert_eq!(call(&slot).unwrap(), Some(b"pem".to_vec()));
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "one keychain call, one dialog"
    );
}

/// #76: a refused dialog is the call's own error, taken like an answer (the backend reports
/// `Refused`, whose fix says the dialog was denied): the start then fails. Another call
/// (another key) while one is remembered runs on its own.
#[test]
fn a_late_refusal_is_the_answer_and_other_calls_run_on_their_own() {
    let slot = keychain::Remembered::new();
    slot.remember(true);
    let short = std::time::Duration::from_millis(20);
    let denied = slot.call("probe", short, KcError::Prompt, || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        Err(KcError::Refused("user denied".into()))
    });
    assert_eq!(denied.unwrap_err().reason(), "keychainPrompt");
    let other = slot.call("get:env:secrets-dek", short * 50, KcError::Prompt, || {
        Ok(Some(b"dek".to_vec()))
    });
    assert_eq!(other.unwrap(), Some(b"dek".to_vec()));
    assert_eq!(
        slot.wait(std::time::Duration::from_secs(5)),
        Waited::Answered
    );
    let answer = slot.call("probe", short, KcError::Prompt, || {
        unreachable!("the remembered answer is taken")
    });
    let refused = answer.unwrap_err();
    assert_eq!(refused, KcError::Refused("user denied".into()));
    assert_eq!(refused.reason(), "keychainError");
    let fix = keychain::unavailable(&refused).fix.unwrap_or_default();
    assert!(fix.contains("denied or cancelled"), "{fix}");
    // Forgotten once taken: nothing waits.
    assert_eq!(slot.wait(std::time::Duration::ZERO), Waited::Idle);
}

/// A keychain call that answers `value` after `delay`, counting every call it starts.
fn slow_call(
    calls: &std::sync::Arc<AtomicUsize>,
    delay: std::time::Duration,
    value: &'static [u8],
) -> impl FnOnce() -> keychain::Answer + Send + 'static {
    let calls = calls.clone();
    move || {
        calls.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(delay);
        Ok(Some(value.to_vec()))
    }
}

/// #76 review: two calls past their deadline together are both remembered, each by its key:
/// `wait` is true once either answers, and each re-ask takes its own answer, never a new call.
#[test]
fn two_calls_past_their_deadline_are_both_remembered() {
    let slot = keychain::Remembered::new();
    slot.remember(true);
    let short = std::time::Duration::from_millis(20);
    let ms = std::time::Duration::from_millis;
    let (a, b) = (
        std::sync::Arc::new(AtomicUsize::new(0)),
        std::sync::Arc::new(AtomicUsize::new(0)),
    );
    let ask = |key: &str, calls: &std::sync::Arc<AtomicUsize>, delay, value| {
        slot.call(key, short, KcError::Prompt, slow_call(calls, delay, value))
    };
    assert!(ask("get:env:identity", &a, ms(200), b"pem").is_err());
    assert!(ask("get:env:secrets-dek", &b, ms(600), b"dek").is_err());
    assert_eq!(slot.wait(ms(5_000)), Waited::Answered, "identity answers");
    assert_eq!(
        ask("get:env:identity", &a, ms(0), b"x").unwrap(),
        Some(b"pem".to_vec())
    );
    // The data key still waits: asking it again starts nothing.
    assert_eq!(
        ask("get:env:secrets-dek", &b, ms(0), b"x").unwrap_err(),
        KcError::Prompt
    );
    assert_eq!(slot.wait(ms(10)), Waited::Waiting);
    assert_eq!(
        slot.wait(ms(5_000)),
        Waited::Answered,
        "the data key answers"
    );
    assert_eq!(
        ask("get:env:secrets-dek", &b, ms(0), b"x").unwrap(),
        Some(b"dek".to_vec())
    );
    assert_eq!(slot.wait(ms(0)), Waited::Idle, "nothing waits");
    assert_eq!((a.load(Ordering::SeqCst), b.load(Ordering::SeqCst)), (1, 1));
}

/// #76 review: outside the start nothing is remembered: a call past its deadline is plainly
/// `past`, and asking again is a new call; turning it off forgets a waiting call.
#[test]
fn outside_the_start_calls_are_plainly_bounded() {
    let slot = keychain::Remembered::new();
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let short = std::time::Duration::from_millis(20);
    let slow = std::time::Duration::from_millis(100);
    for _ in 0..2 {
        let r = slot.call(
            "probe",
            short,
            KcError::Prompt,
            slow_call(&calls, slow, b""),
        );
        assert_eq!(r.unwrap_err(), KcError::Prompt);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    slot.remember(true);
    assert!(
        slot.call(
            "probe",
            short,
            KcError::Prompt,
            slow_call(&calls, slow, b"")
        )
        .is_err()
    );
    assert_eq!(slot.wait(std::time::Duration::ZERO), Waited::Waiting);
    // Starts nest: the inner one ending keeps remembering; the last one forgets.
    slot.remember(true);
    slot.remember(false);
    assert_eq!(slot.wait(std::time::Duration::ZERO), Waited::Waiting);
    slot.remember(false);
    assert_eq!(
        slot.wait(std::time::Duration::ZERO),
        Waited::Idle,
        "forgotten"
    );
}

/// A raw keychain whose reads and writes answer after a delay, counting raw calls by kind.
struct SlowRaw {
    entries: std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    delay: std::time::Duration,
    gets: AtomicUsize,
    sets: AtomicUsize,
    probes: AtomicUsize,
}

impl Keychain for SlowRaw {
    fn probe(&self) -> Result<(), KcError> {
        self.probes.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay);
        Ok(())
    }
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KcError> {
        self.gets.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay);
        Ok(self.entries.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError> {
        self.sets.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay);
        self.entries
            .lock()
            .unwrap()
            .insert(account.to_owned(), value.to_vec());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<bool, KcError> {
        Ok(self.entries.lock().unwrap().remove(account).is_some())
    }
}

fn slow_raw(delay_ms: u64) -> std::sync::Arc<SlowRaw> {
    std::sync::Arc::new(SlowRaw {
        entries: Default::default(),
        delay: std::time::Duration::from_millis(delay_ms),
        gets: AtomicUsize::new(0),
        sets: AtomicUsize::new(0),
        probes: AtomicUsize::new(0),
    })
}

/// #76 review: the chain `OsKeychain` is (`keychain::os()`: `Deadlined` over the raw keychain
/// and a `Remembered`), with a slow fake raw keychain: during the start a re-ask of the same key
/// reuses the in-flight call (one raw call, not two); a write forgets the remembered read, so
/// no stale value comes back; after the start every call is plainly bounded again.
#[test]
fn the_keychain_chain_reuses_the_in_flight_call_only_during_the_start() {
    let memo: &'static keychain::Remembered = Box::leak(Box::new(keychain::Remembered::new()));
    let raw = slow_raw(150);
    raw.entries
        .lock()
        .unwrap()
        .insert("env:identity".into(), b"old".to_vec());
    let short = std::time::Duration::from_millis(20);
    let kc = keychain::Deadlined::new(raw.clone(), memo, short);
    let (past, long) = (keychain::timed_out(), std::time::Duration::from_secs(5));
    memo.remember(true);
    assert_eq!(kc.probe().unwrap_err(), past);
    assert_eq!(kc.get("env:identity").unwrap_err(), past);
    assert_eq!(kc.get("env:identity").unwrap_err(), past, "still waiting");
    assert_eq!(memo.wait(long), Waited::Answered);
    assert_eq!(memo.wait(long), Waited::Answered);
    kc.probe().unwrap();
    assert_eq!(kc.get("env:identity").unwrap(), Some(b"old".to_vec()));
    assert_eq!(
        raw.gets.load(Ordering::SeqCst),
        1,
        "one raw read, one dialog"
    );
    assert_eq!(raw.probes.load(Ordering::SeqCst), 1);
    // A write forgets a remembered read of its account: the next read is a new call.
    assert!(kc.get("env:identity").is_err());
    let fast = keychain::Deadlined::new(raw.clone(), memo, long);
    fast.set("env:identity", b"new").unwrap();
    assert_eq!(memo.wait(long), Waited::Idle, "the stale read is forgotten");
    assert!(
        kc.get("env:identity").is_err(),
        "a new call, not the stale answer"
    );
    assert_eq!(memo.wait(long), Waited::Answered);
    assert_eq!(kc.get("env:identity").unwrap(), Some(b"new".to_vec()));
    assert_eq!(raw.gets.load(Ordering::SeqCst), 3);
    // After the start: plainly bounded, every ask a new raw call.
    memo.remember(false);
    assert!(kc.get("env:identity").is_err());
    assert!(kc.get("env:identity").is_err());
    assert_eq!(raw.gets.load(Ordering::SeqCst), 5);
}

/// #76 re-review: a write past its deadline at the start is never remembered, so nothing waits
/// (`Idle`): the start gives up instead of writing again (one raw write, never a second key).
#[test]
fn a_write_past_its_deadline_leaves_nothing_to_wait_for() {
    let memo: &'static keychain::Remembered = Box::leak(Box::new(keychain::Remembered::new()));
    let raw = slow_raw(150);
    let kc = keychain::Deadlined::new(raw.clone(), memo, std::time::Duration::from_millis(20));
    memo.remember(true);
    assert_eq!(
        kc.set("env:identity", b"a").unwrap_err(),
        keychain::timed_out()
    );
    assert_eq!(
        memo.wait(std::time::Duration::from_millis(500)),
        Waited::Idle
    );
    assert_eq!(raw.sets.load(Ordering::SeqCst), 1);
    memo.remember(false);
}

/// #76 re-review: only a person refusing a dialog is `Refused`, told by its `OSStatus`. The
/// strings are security-framework 3.7's `Debug` of its `Error` (`base.rs`), which keyring 3.6
/// boxes into `PlatformFailure`: a version bump that changes that format must update them.
#[test]
fn a_refusal_is_told_by_its_os_status() {
    assert_eq!(
        keychain::os_status(r#"Error { code: -128, message: "User canceled the operation." }"#),
        Some(-128)
    );
    assert_eq!(keychain::os_status("Error { code: -25293 }"), Some(-25293));
    assert_eq!(keychain::os_status("something else"), None);
    let mac = cfg!(target_os = "macos");
    assert_eq!(keychain::refused(Some(-128)), mac);
    assert_eq!(keychain::refused(Some(-25293)), mac);
    assert!(!keychain::refused(Some(-25308)));
    assert!(!keychain::refused(None));
}
