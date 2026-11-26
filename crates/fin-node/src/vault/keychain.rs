//! The vault's keychain backend (5B Decision 4): the OS keychain through `keyring` (macOS
//! Keychain, Windows Credential Manager, the Secret Service on Linux), service `finisher`,
//! account `<envId>:<name>`, and the choice between it and the file store.
//!
//! **Never a prompt, never a blocked start:** in `auto` mode the keychain is probed first
//! (`Keychain::probe`). On Linux that asks the Secret Service whether its default collection is
//! locked without unlocking it, because `keyring` unlocks a locked collection and unlocking
//! prompts; a locked or absent Secret Service, or any error, picks the file store, and
//! `choose` reports why. `keychain` mode insists on the keychain and fails instead. Every later
//! call checks the lock again and runs under a 2 s deadline ([`Deadlined`]); on macOS a call past it
//! is most likely waiting on a Keychain dialog (`keychainPrompt`, #76). Napi-free,
//! so `tests/vault.rs` includes it by path and drives `choose` with a fake.
//!
//! **A dialog outlives the deadline (#76).** The Keychain's dialog answers the request that
//! raised it, and an "Always Allow" given after that process exited does not stick. So while the
//! server starts ([`Remembered::remember`], `keychainAtStart` in JS) the probe and the reads are
//! [`Remembered`], each by its own key: a call past its deadline is kept, still running on its
//! thread, and the same call asked again gets its answer once it comes (or `keychainPrompt` while
//! it has not), never a second call and a second dialog. The start waits on them
//! ([`Remembered::wait`], `keychainWait` in JS). Writes and deletes stay plainly bounded and
//! forget a remembered read of their account (its value would be stale); one past its deadline
//! leaves nothing waiting (`Waited::Idle`), so the start fails as before instead of writing again.
//! Once the start is over every call is plainly bounded again ([`Deadlined`]).

use fin_core::CoreError;
use serde_json::json;

pub const SERVICE: &str = "finisher";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KcError {
    /// The keychain is there but locked: using it would prompt. Only the Secret Service is
    /// asked (Linux); elsewhere a lock surfaces as the backend's own error.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Locked,
    /// No keychain answers (no Secret Service on a headless host, no session bus).
    Absent(String),
    /// A call past its deadline on macOS (#76): most likely the keychain is there and waiting
    /// for the person (the Keychain asks whether Finisher may read its item after a signature
    /// change, or for the password of a locked keychain), though a slow or hung `securityd`
    /// (after a wake, say) times out the same way; the code cannot tell which.
    Prompt,
    /// The person denied or cancelled a Keychain dialog (macOS `errSecAuthFailed` or
    /// `errSecUserCanceled`). Still `keychainError`; only its fix differs.
    Refused(String),
    /// Anything else the backend reported.
    Other(String),
}

impl KcError {
    /// The closed reason word for `server.status` (never the backend's own text).
    pub fn reason(&self) -> &'static str {
        match self {
            KcError::Locked => "keychainLocked",
            KcError::Absent(_) => "keychainAbsent",
            KcError::Prompt => "keychainPrompt",
            KcError::Refused(_) | KcError::Other(_) => "keychainError",
        }
    }
}

pub trait Keychain: Send + Sync {
    /// Whether the keychain answers now without asking the person anything.
    fn probe(&self) -> Result<(), KcError>;
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KcError>;
    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError>;
    fn delete(&self, account: &str) -> Result<bool, KcError>;
}

/// `FIN_SECRETS`: `auto` (the default), `keychain` or `file`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Keychain,
    File,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Mode, CoreError> {
        match s {
            "" | "auto" => Ok(Mode::Auto),
            "keychain" => Ok(Mode::Keychain),
            "file" => Ok(Mode::File),
            _ => Err(
                CoreError::new("INVALID_REQUEST", "FIN_SECRETS is auto, keychain or file")
                    .with_details(json!({ "field": "FIN_SECRETS" })),
            ),
        }
    }
}

/// What `choose` picked: the keychain, or the file store and why (`None`: it was asked for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Keychain,
    File { reason: Option<&'static str> },
}

/// Picks the backend for `mode`, probing `kc` only when the keychain could be used.
pub fn choose(mode: Mode, kc: &dyn Keychain) -> Result<Choice, CoreError> {
    match mode {
        Mode::File => Ok(Choice::File { reason: None }),
        Mode::Auto => Ok(match kc.probe() {
            Ok(()) => Choice::Keychain,
            Err(e) => Choice::File {
                reason: Some(e.reason()),
            },
        }),
        Mode::Keychain => match kc.probe() {
            Ok(()) => Ok(Choice::Keychain),
            Err(e) => Err(unavailable(&e)),
        },
    }
}

/// `SECRET_STORE_UNAVAILABLE` for a keychain that `keychain` mode insisted on, or that failed later.
pub fn unavailable(e: &KcError) -> CoreError {
    let fix = match e {
        KcError::Prompt => {
            "If a Keychain dialog is showing on this Mac, unlock or answer it (an access dialog's Always Allow lets the server in from now on); then retry."
        }
        KcError::Refused(_) => {
            "The Keychain dialog was denied or cancelled, so the server cannot read its secrets. Restart the server and, when the dialog asks, choose Always Allow (or enter the keychain's password)."
        }
        _ => {
            "Unlock the system keychain, or let the server keep its secrets in files in its private data folder."
        }
    };
    CoreError::new(
        "SECRET_STORE_UNAVAILABLE",
        "the system keychain cannot be used now",
    )
    .with_details(json!({ "reason": e.reason() }))
    .with_fix(fix)
}

/// The keychain account of `name` in `env_id`.
pub fn account(env_id: &str, name: &str) -> String {
    format!("{env_id}:{name}")
}

/// How long one keychain call may take before it counts as unavailable (a hung D-Bus
/// activation, a daemon waiting for a confirmation): the server never blocks on it.
pub const DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// What a keychain call past `DEADLINE` is. On macOS the Keychain is local and answers at once
/// unless it shows a dialog (a new signature asks again) or `securityd` is slow or hung (after a
/// wake, say); the dialog is the likely case and the one a person can act on, so it is `Prompt`,
/// whose fix covers both. (A session without GUI access, SSH or a LaunchDaemon, cannot show a
/// dialog; telling it apart would need `SessionGetInfo` through FFI, which this crate does not
/// do.) Elsewhere nothing prompts (Linux asks the lock first and never unlocks; Windows'
/// Credential Manager never asks), so it is a backend that does not answer (a hung D-Bus
/// activation): `Absent`.
pub fn timed_out() -> KcError {
    if cfg!(target_os = "macos") {
        KcError::Prompt
    } else {
        KcError::Absent("timeout".into())
    }
}

/// Runs `f` on its own thread and waits at most `deadline` for it; past it the call is `past`
/// (the thread is left to finish on its own).
pub fn within<T: Send + 'static>(
    deadline: std::time::Duration,
    past: KcError,
    f: impl FnOnce() -> Result<T, KcError> + Send + 'static,
) -> Result<T, KcError> {
    spawn(f)?.recv_timeout(deadline).unwrap_or(Err(past))
}

/// A keychain answer: a read's value, or `None` (a probe's success, or no entry).
pub type Answer = Result<Option<Vec<u8>>, KcError>;

enum Held {
    Waiting(std::sync::mpsc::Receiver<Answer>),
    Answered(Answer),
}

struct State {
    /// How many starts are remembering (`remember`): calls are remembered while it is not 0.
    starts: u32,
    /// Each call past its deadline by its key (`probe`, `get:<account>`).
    calls: std::collections::BTreeMap<String, Held>,
}

/// The keychain calls a person may be answering (module docs), each by its key (`probe`,
/// `get:<account>`), so only the same call asked again takes its answer.
///
/// The vault's calls come from one thread (the JS main thread, synchronously), so between
/// finding no remembered call for a key and remembering the new one no other call of that key
/// runs; two threads asking the same key at once could each start a call (each one bounded).
pub struct Remembered(std::sync::Mutex<State>);

impl Default for Remembered {
    fn default() -> Self {
        Self::new()
    }
}

/// What [`Remembered::wait`] saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// A remembered call answered: asking it again takes its answer.
    Answered,
    /// Every remembered call still waits.
    Waiting,
    /// No remembered call waits: nothing a person could answer (a write past its deadline,
    /// say), so waiting is pointless.
    Idle,
}

impl Waited {
    /// The word `keychainWait` answers JS with.
    pub fn word(self) -> &'static str {
        match self {
            Waited::Answered => "answered",
            Waited::Waiting => "waiting",
            Waited::Idle => "idle",
        }
    }
}

/// Takes a waiting call's answer if it came: `true` when it is answered now.
fn settle(held: &mut Held) -> bool {
    if let Held::Waiting(rx) = held {
        match rx.try_recv() {
            Ok(a) => *held = Held::Answered(a),
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                *held = Held::Answered(Err(ended()));
            }
        }
    }
    true
}

/// `f` on its own thread, its answer on the channel returned.
fn spawn<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, KcError> + Send + 'static,
) -> Result<std::sync::mpsc::Receiver<Result<T, KcError>>, KcError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("fin-keychain".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| KcError::Other(e.to_string()))?;
    Ok(rx)
}

impl Remembered {
    pub const fn new() -> Self {
        Remembered(std::sync::Mutex::new(State {
            starts: 0,
            calls: std::collections::BTreeMap::new(),
        }))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Remembers calls past their deadline from now on (`true`, as a start begins), or no
    /// longer (`false`, as it ends: started or gave up). Starts nest (a count): once the last
    /// one ends, every call is forgotten.
    #[cfg_attr(test, allow(dead_code))] // the lib's caller is called from JS only
    pub fn remember(&self, on: bool) {
        let mut s = self.state();
        s.starts = if on {
            s.starts.saturating_add(1)
        } else {
            s.starts.saturating_sub(1)
        };
        if s.starts == 0 {
            s.calls.clear();
        }
    }

    /// Forgets call `key` (a write or a delete of its account makes its answer stale).
    pub fn forget(&self, key: &str) {
        self.state().calls.remove(key);
    }

    /// `f` as call `key` under `deadline` (`past`: what a call past it is). While remembering,
    /// when `key` is a remembered call: its answer if it came (then it is forgotten), else `past`
    /// again, starting nothing; and a new call past its deadline is remembered. Otherwise a plain
    /// bounded call ([`within`]).
    pub fn call(
        &self,
        key: &str,
        deadline: std::time::Duration,
        past: KcError,
        f: impl FnOnce() -> Answer + Send + 'static,
    ) -> Answer {
        {
            let mut s = self.state();
            if s.starts == 0 {
                drop(s);
                return within(deadline, past, f);
            }
            if let Some(held) = s.calls.get_mut(key) {
                if !settle(held) {
                    return Err(past);
                }
                if let Some(Held::Answered(a)) = s.calls.remove(key) {
                    return a;
                }
            }
        }
        let rx = spawn(f)?;
        match rx.recv_timeout(deadline) {
            Ok(a) => a,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let mut s = self.state();
                if s.starts > 0 {
                    s.calls.insert(key.to_owned(), Held::Waiting(rx));
                }
                Err(past)
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(ended()),
        }
    }

    /// Waits at most `limit` for any remembered call still waiting ([`Waited`]). An answer
    /// already taken, or one no call asks again, never counts.
    #[cfg_attr(test, allow(dead_code))] // the lib's caller is called from JS only
    pub fn wait(&self, limit: std::time::Duration) -> Waited {
        const STEP: std::time::Duration = std::time::Duration::from_millis(10);
        let end = std::time::Instant::now() + limit;
        loop {
            {
                let mut s = self.state();
                let mut waiting = false;
                for held in s.calls.values_mut() {
                    if let Held::Waiting(_) = held {
                        if settle(held) {
                            return Waited::Answered;
                        }
                        waiting = true;
                    }
                }
                if !waiting {
                    return Waited::Idle;
                }
            }
            let now = std::time::Instant::now();
            if now >= end {
                return Waited::Waiting;
            }
            std::thread::sleep(STEP.min(end - now));
        }
    }
}

/// A keychain call whose thread ended without an answer.
fn ended() -> KcError {
    KcError::Other("the keychain call ended without an answer".into())
}

/// The process's remembered keychain calls ([`Remembered`]).
pub static REMEMBERED: Remembered = Remembered::new();

/// The key a read of `account` is remembered by.
fn get_key(account: &str) -> String {
    format!("get:{account}")
}

/// A keychain whose every call runs on its own thread under `deadline` ([`timed_out`] past it),
/// remembered in `memo` while the server starts (module docs). `raw` is the keychain itself,
/// which may block (a dialog); tests give a fake one.
pub struct Deadlined {
    raw: std::sync::Arc<dyn Keychain>,
    memo: &'static Remembered,
    deadline: std::time::Duration,
}

impl Deadlined {
    pub fn new(
        raw: std::sync::Arc<dyn Keychain>,
        memo: &'static Remembered,
        deadline: std::time::Duration,
    ) -> Self {
        Deadlined {
            raw,
            memo,
            deadline,
        }
    }
}

/// The OS keychain: `keyring` under [`DEADLINE`], remembered in [`REMEMBERED`].
pub fn os() -> Deadlined {
    Deadlined::new(std::sync::Arc::new(Keyring), &REMEMBERED, DEADLINE)
}

impl Keychain for Deadlined {
    fn probe(&self) -> Result<(), KcError> {
        let raw = self.raw.clone();
        self.memo
            .call("probe", self.deadline, timed_out(), move || {
                raw.probe().map(|()| None)
            })
            .map(|_| ())
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KcError> {
        let (raw, owned) = (self.raw.clone(), account.to_owned());
        self.memo
            .call(&get_key(account), self.deadline, timed_out(), move || {
                raw.get(&owned)
            })
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError> {
        self.memo.forget(&get_key(account));
        let (raw, account, value) = (self.raw.clone(), account.to_owned(), value.to_vec());
        within(self.deadline, timed_out(), move || {
            raw.set(&account, &value)
        })
    }

    fn delete(&self, account: &str) -> Result<bool, KcError> {
        self.memo.forget(&get_key(account));
        let (raw, account) = (self.raw.clone(), account.to_owned());
        within(self.deadline, timed_out(), move || raw.delete(&account))
    }
}

/// The OS keychain itself through `keyring`: calls may block (a dialog), so only [`Deadlined`]
/// runs them.
pub struct Keyring;

fn kc_err(e: keyring::Error) -> KcError {
    match e {
        keyring::Error::NoStorageAccess(inner) => KcError::Absent(inner.to_string()),
        keyring::Error::PlatformFailure(inner) => {
            if refused(os_status(&format!("{inner:?}"))) {
                KcError::Refused(inner.to_string())
            } else {
                KcError::Other(inner.to_string())
            }
        }
        other => KcError::Other(other.to_string()),
    }
}

/// The macOS `OSStatus` in a `security-framework` error's debug form (`Error { code: -128, … }`;
/// `keyring` boxes it as a plain error, and this crate does not depend on that one).
pub fn os_status(debug: &str) -> Option<i32> {
    let rest = debug.strip_prefix("Error { code: ")?;
    let end = rest.find(|c: char| c != '-' && !c.is_ascii_digit())?;
    rest[..end].parse().ok()
}

/// Whether `status` is a person refusing a Keychain dialog: `errSecUserCanceled` (-128, Cancel
/// on a password prompt) or `errSecAuthFailed` (-25293, Deny on an access dialog).
pub fn refused(status: Option<i32>) -> bool {
    cfg!(target_os = "macos") && matches!(status, Some(-128 | -25293))
}

/// Before every keychain call: on Linux the default collection must be unlocked now (it may
/// have locked since the vault opened), because `keyring` would unlock it, and that prompts.
fn unlocked_now() -> Result<(), KcError> {
    #[cfg(target_os = "linux")]
    linux_unlocked()?;
    Ok(())
}

impl Keychain for Keyring {
    fn probe(&self) -> Result<(), KcError> {
        unlocked_now()?;
        // A read of an account no one writes: `NoEntry` is the healthy answer. On Linux it runs
        // only once the default collection is known to be unlocked, so it cannot prompt.
        match keyring::Entry::new(SERVICE, "probe:finisher").and_then(|e| e.get_secret()) {
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(kc_err(e)),
        }
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KcError> {
        unlocked_now()?;
        match keyring::Entry::new(SERVICE, account).and_then(|e| e.get_secret()) {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(kc_err(e)),
        }
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError> {
        unlocked_now()?;
        keyring::Entry::new(SERVICE, account)
            .and_then(|e| e.set_secret(value))
            .map_err(kc_err)
    }

    fn delete(&self, account: &str) -> Result<bool, KcError> {
        unlocked_now()?;
        match keyring::Entry::new(SERVICE, account).and_then(|e| e.delete_credential()) {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(e) => Err(kc_err(e)),
        }
    }
}

/// The Secret Service's default collection, asked whether it is locked: never unlocked here.
#[cfg(target_os = "linux")]
fn linux_unlocked() -> Result<(), KcError> {
    use secret_service::EncryptionType;
    use secret_service::blocking::SecretService;
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none()
        && std::env::var_os("XDG_RUNTIME_DIR").is_none()
    {
        return Err(KcError::Absent("no session bus".into()));
    }
    let ss =
        SecretService::connect(EncryptionType::Dh).map_err(|e| KcError::Absent(e.to_string()))?;
    let collection = ss
        .get_default_collection()
        .map_err(|e| KcError::Absent(e.to_string()))?;
    match collection.is_locked() {
        Ok(false) => Ok(()),
        Ok(true) => Err(KcError::Locked),
        Err(e) => Err(KcError::Other(e.to_string())),
    }
}
