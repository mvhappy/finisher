//! Test hook (#76, `test-hooks` builds only): a fake keychain in place of the OS one, so
//! finisherd's tests drive a start's wait on a Keychain dialog through the real chain (`Vault`,
//! [`keychain::Deadlined`], [`keychain::REMEMBERED`]) without touching the real keychain. The
//! first read of each name in `slow` answers only after `delayMs`, past a `deadlineMs` that
//! stands in for the 2 s one (a name also in `deny` then answers a refused dialog), and so does
//! the first write of each name in `slowWrites`; every write of a name in `refuseWrites` fails
//! (#865: a keychain that answers reads but refuses new entries); `seed` fills it first. Every
//! raw call is logged.

#![cfg_attr(test, allow(dead_code))] // called from JS only

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use napi_derive::napi;

use super::keychain::{self, Deadlined, KcError, Keychain};

struct Fake {
    entries: Mutex<HashMap<String, Vec<u8>>>,
    slow: Mutex<HashSet<String>>,
    deny: HashSet<String>,
    slow_writes: Mutex<HashSet<String>>,
    refuse_writes: HashSet<String>,
    delay: Duration,
    log: Mutex<Vec<String>>,
}

impl Fake {
    /// Whether the first call of `account`'s name in `names` is still to come (then it is taken).
    fn first(names: &Mutex<HashSet<String>>, account: &str) -> bool {
        let name = account.split_once(':').map_or(account, |(_, n)| n);
        names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name)
    }

    fn note(&self, call: String) {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }
}

impl Keychain for Fake {
    fn probe(&self) -> Result<(), KcError> {
        self.note("probe".into());
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KcError> {
        self.note(format!("get:{account}"));
        if Fake::first(&self.slow, account) {
            std::thread::sleep(self.delay);
            let name = account.split_once(':').map_or(account, |(_, n)| n);
            if self.deny.contains(name) {
                return Err(KcError::Refused(
                    "the person denied the dialog (fake)".into(),
                ));
            }
        }
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(entries.get(account).cloned())
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError> {
        self.note(format!("set:{account}"));
        let name = account.split_once(':').map_or(account, |(_, n)| n);
        if self.refuse_writes.contains(name) {
            return Err(KcError::Other(
                "the keychain refused the write (fake)".into(),
            ));
        }
        if Fake::first(&self.slow_writes, account) {
            std::thread::sleep(self.delay);
        }
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.insert(account.to_owned(), value.to_vec());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<bool, KcError> {
        self.note(format!("delete:{account}"));
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(entries.remove(account).is_some())
    }
}

static FAKE: Mutex<Option<(Arc<Fake>, Duration)>> = Mutex::new(None);

/// The fake keychain under its deadline, when a test set one.
pub fn current() -> Option<Deadlined> {
    let fake = FAKE.lock().unwrap_or_else(PoisonError::into_inner);
    fake.as_ref().map(|(f, deadline)| {
        let raw: Arc<dyn Keychain> = f.clone();
        Deadlined::new(raw, &keychain::REMEMBERED, *deadline)
    })
}

#[napi(object)]
pub struct KeychainFake {
    /// Names (`identity`, `secrets-dek`) whose first read answers only after `delay_ms`.
    pub slow: Vec<String>,
    /// Names in `slow` whose slow read answers a refused dialog.
    pub deny: Option<Vec<String>>,
    /// Names whose first write answers only after `delay_ms`.
    pub slow_writes: Option<Vec<String>>,
    /// Names every write of which fails (`keychainError`).
    pub refuse_writes: Option<Vec<String>>,
    /// Accounts (`<envId>:<name>`) and their UTF-8 values the fake starts with.
    pub seed: Option<HashMap<String, String>>,
    pub delay_ms: u32,
    /// The deadline standing in for the 2 s one.
    pub deadline_ms: u32,
}

/// Puts a new fake keychain in place of the OS one (`undefined`: the OS one again).
#[napi]
pub fn keychain_fake_for_test(fake: Option<KeychainFake>) {
    let next = fake.map(|f| {
        let fake = Fake {
            entries: Mutex::new(
                f.seed
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(k, v)| (k, v.into_bytes()))
                    .collect(),
            ),
            slow: Mutex::new(f.slow.into_iter().collect()),
            deny: f.deny.unwrap_or_default().into_iter().collect(),
            slow_writes: Mutex::new(f.slow_writes.unwrap_or_default().into_iter().collect()),
            refuse_writes: f.refuse_writes.unwrap_or_default().into_iter().collect(),
            delay: Duration::from_millis(u64::from(f.delay_ms)),
            log: Mutex::new(Vec::new()),
        };
        (
            Arc::new(fake),
            Duration::from_millis(u64::from(f.deadline_ms)),
        )
    });
    *FAKE.lock().unwrap_or_else(PoisonError::into_inner) = next;
}

/// The fake keychain's raw calls so far (`get:<account>`, `set:<account>`, …).
#[napi]
pub fn keychain_fake_calls_for_test() -> Vec<String> {
    let fake = FAKE.lock().unwrap_or_else(PoisonError::into_inner);
    fake.as_ref().map_or_else(Vec::new, |(f, _)| {
        f.log.lock().unwrap_or_else(PoisonError::into_inner).clone()
    })
}
