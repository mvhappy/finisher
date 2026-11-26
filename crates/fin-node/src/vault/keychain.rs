//! The vault's keychain backend (5B Decision 4): the OS keychain through `keyring` (macOS
//! Keychain, Windows Credential Manager, the Secret Service on Linux), service `finisher`,
//! account `<envId>:<name>`, and the choice between it and the file store.
//!
//! **Never a prompt, never a blocked start:** in `auto` mode the keychain is probed first
//! (`Keychain::probe`). On Linux that asks the Secret Service whether its default collection is
//! locked without unlocking it, because `keyring` unlocks a locked collection and unlocking
//! prompts; a locked or absent Secret Service, or any error, picks the file store, and
//! `choose` reports why. `keychain` mode insists on the keychain and fails instead. Every later
//! call checks the lock again and runs under a 2 s deadline (`bounded`); on macOS a call past it
//! is most likely waiting on a Keychain dialog (`keychainPrompt`, #76). Napi-free,
//! so `tests/vault.rs` includes it by path and drives `choose` with a fake.
//!
//! **A dialog outlives the deadline (#76).** The Keychain's dialog answers the request that
//! raised it, and an "Always Allow" given after that process exited does not stick. So the
//! probe and the reads are [`Remembered`]: a call past its deadline is kept, still running on
//! its thread, and the same call asked again gets its answer once it comes (or `keychainPrompt`
//! while it has not), never a second call and a second dialog. The server's start waits on it
//! ([`Remembered::wait`], `keychainWait` in JS); writes and deletes stay plainly bounded.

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
            KcError::Other(_) => "keychainError",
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

/// The OS keychain through `keyring`.
pub struct OsKeychain;

fn kc_err(e: keyring::Error) -> KcError {
    match e {
        keyring::Error::NoStorageAccess(inner) => KcError::Absent(inner.to_string()),
        keyring::Error::PlatformFailure(inner) => KcError::Other(inner.to_string()),
        other => KcError::Other(other.to_string()),
    }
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

/// Runs `f` on its own thread and waits at most `DEADLINE` for it; past it the call is
/// [`timed_out`] (the thread is left to finish on its own).
fn bounded<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, KcError> + Send + 'static,
) -> Result<T, KcError> {
    within(DEADLINE, timed_out(), f)
}

/// [`bounded`] with its deadline and its answer past it given (tests: a short one).
pub fn within<T: Send + 'static>(
    deadline: std::time::Duration,
    past: KcError,
    f: impl FnOnce() -> Result<T, KcError> + Send + 'static,
) -> Result<T, KcError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("fin-keychain".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| KcError::Other(e.to_string()))?;
    rx.recv_timeout(deadline).unwrap_or(Err(past))
}

/// A keychain answer: a read's value, or `None` (a probe's success, or no entry).
pub type Answer = Result<Option<Vec<u8>>, KcError>;

enum Held {
    Waiting(std::sync::mpsc::Receiver<Answer>),
    Answered(Answer),
}

/// The one keychain call a person may be answering (module docs): `key` names the call (`probe`,
/// `get:<account>`), so only the same call asked again takes its answer.
pub struct Remembered(std::sync::Mutex<Option<(String, Held)>>);

impl Default for Remembered {
    fn default() -> Self {
        Self::new()
    }
}

impl Remembered {
    pub const fn new() -> Self {
        Remembered(std::sync::Mutex::new(None))
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<(String, Held)>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `f` as call `key` under `deadline` (`past`: what a call past it is). When `key` is the
    /// call still remembered, its answer if it came (then it is forgotten), else `past` again,
    /// starting nothing. A new call past its deadline is remembered, unless another is already.
    pub fn call(
        &self,
        key: &str,
        deadline: std::time::Duration,
        past: KcError,
        f: impl FnOnce() -> Answer + Send + 'static,
    ) -> Answer {
        {
            let mut slot = self.slot();
            if let Some((k, held)) = slot.as_mut()
                && k == key
            {
                if let Held::Waiting(rx) = held {
                    match rx.try_recv() {
                        Ok(a) => *held = Held::Answered(a),
                        Err(std::sync::mpsc::TryRecvError::Empty) => return Err(past),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            *held = Held::Answered(Err(ended()));
                        }
                    }
                }
                if let Some((_, Held::Answered(a))) = slot.take() {
                    return a;
                }
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("fin-keychain".into())
            .spawn(move || {
                let _ = tx.send(f());
            })
            .map_err(|e| KcError::Other(e.to_string()))?;
        match rx.recv_timeout(deadline) {
            Ok(a) => a,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let mut slot = self.slot();
                if slot.is_none() {
                    *slot = Some((key.to_owned(), Held::Waiting(rx)));
                }
                Err(past)
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(ended()),
        }
    }

    /// Waits at most `limit` for the remembered call: `true` once none is waiting (it answered,
    /// or there is none), so asking the same call again takes its answer.
    pub fn wait(&self, limit: std::time::Duration) -> bool {
        let mut slot = self.slot();
        let Some((_, held)) = slot.as_mut() else {
            return true;
        };
        let Held::Waiting(rx) = held else {
            return true;
        };
        let answer = match rx.recv_timeout(limit) {
            Ok(a) => a,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return false,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(ended()),
        };
        *held = Held::Answered(answer);
        true
    }
}

/// A keychain call whose thread ended without an answer.
fn ended() -> KcError {
    KcError::Other("the keychain call ended without an answer".into())
}

/// The process's remembered keychain call ([`Remembered`]).
pub static REMEMBERED: Remembered = Remembered::new();

/// Before every keychain call: on Linux the default collection must be unlocked now (it may
/// have locked since the vault opened), because `keyring` would unlock it, and that prompts.
fn unlocked_now() -> Result<(), KcError> {
    #[cfg(target_os = "linux")]
    linux_unlocked()?;
    Ok(())
}

impl Keychain for OsKeychain {
    fn probe(&self) -> Result<(), KcError> {
        REMEMBERED
            .call("probe", DEADLINE, timed_out(), || {
                unlocked_now()?;
                // A read of an account no one writes: `NoEntry` is the healthy answer. On Linux it
                // runs only once the default collection is known to be unlocked, so it cannot prompt.
                match keyring::Entry::new(SERVICE, "probe:finisher").and_then(|e| e.get_secret()) {
                    Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
                    Err(e) => Err(kc_err(e)),
                }
            })
            .map(|_| ())
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KcError> {
        let key = format!("get:{account}");
        let account = account.to_owned();
        REMEMBERED.call(&key, DEADLINE, timed_out(), move || {
            unlocked_now()?;
            match keyring::Entry::new(SERVICE, &account).and_then(|e| e.get_secret()) {
                Ok(v) => Ok(Some(v)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(e) => Err(kc_err(e)),
            }
        })
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError> {
        let (account, value) = (account.to_owned(), value.to_vec());
        bounded(move || {
            unlocked_now()?;
            keyring::Entry::new(SERVICE, &account)
                .and_then(|e| e.set_secret(&value))
                .map_err(kc_err)
        })
    }

    fn delete(&self, account: &str) -> Result<bool, KcError> {
        let account = account.to_owned();
        bounded(move || {
            unlocked_now()?;
            match keyring::Entry::new(SERVICE, &account).and_then(|e| e.delete_credential()) {
                Ok(()) => Ok(true),
                Err(keyring::Error::NoEntry) => Ok(false),
                Err(e) => Err(kc_err(e)),
            }
        })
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
