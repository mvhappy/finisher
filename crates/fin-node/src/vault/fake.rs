//! Test hook (#76, `test-hooks` builds only): a fake keychain in place of the OS one, so
//! finisherd's tests drive a start's wait on a Keychain dialog through the real chain (`Vault`,
//! [`keychain::Deadlined`], [`keychain::REMEMBERED`]) without touching the real keychain. The
//! first read of each name in `slow` answers only after `delayMs`, past a `deadlineMs` that
//! stands in for the 2 s one; every raw call is logged.

#![cfg_attr(test, allow(dead_code))] // called from JS only

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use napi_derive::napi;

use super::keychain::{self, Deadlined, KcError, Keychain};

struct Fake {
    entries: Mutex<HashMap<String, Vec<u8>>>,
    slow: Mutex<HashSet<String>>,
    delay: Duration,
    log: Mutex<Vec<String>>,
}

impl Fake {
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
        let name = account.split_once(':').map_or(account, |(_, n)| n);
        let slow = self
            .slow
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name);
        if slow {
            std::thread::sleep(self.delay);
        }
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(entries.get(account).cloned())
    }

    fn set(&self, account: &str, value: &[u8]) -> Result<(), KcError> {
        self.note(format!("set:{account}"));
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
    pub delay_ms: u32,
    /// The deadline standing in for the 2 s one.
    pub deadline_ms: u32,
}

/// Puts a new, empty fake keychain in place of the OS one (`undefined`: the OS one again).
#[napi]
pub fn keychain_fake_for_test(fake: Option<KeychainFake>) {
    let next = fake.map(|f| {
        let fake = Fake {
            entries: Mutex::new(HashMap::new()),
            slow: Mutex::new(f.slow.into_iter().collect()),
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
