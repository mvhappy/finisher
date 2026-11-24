//! The no-network WFP filter (#441, owner decision 2026-11-24, option 1′): one block filter per
//! IP version at `ALE_AUTH_CONNECT`, under Finisher's own provider and sublayer, matching a token
//! that is an AppContainer (a package id that is not the NULL SID) and carries the Finisher-wide
//! [`NO_NETWORK`](super::capability::NO_NETWORK) capability. No address condition: every
//! destination (loopback, the host's own addresses, the LAN, the internet) fails alike, so a
//! container cannot tell an open port of the host from a closed one.
//!
//! Adding it needs an administrator (the base filtering engine refuses a medium-integrity token,
//! #441 measurements): [`install`] is the one-off elevated step (persistent objects, removed by
//! [`uninstall`]); [`hold`] adds the same filters in a dynamic session, removed when the session
//! closes (the elevated probe and tests). [`installed`] reads whether the filters are there.
//!
//! Frozen from the first install (auto-update cannot change the filter without elevation): the
//! keys below, the capability's name and the conditions. A change ships as new keys beside the
//! old ones, never as an edit.
//!
//! Safety of the condition: the user-id condition's descriptor allows Everyone, so on its own it
//! would match every token; the AppContainer access check also needs the capability ACE, and the
//! package-id condition keeps every token that is not an AppContainer out (both must hold).

use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    FWP_E_ALREADY_EXISTS, FWP_E_FILTER_NOT_FOUND, FWP_E_PROVIDER_NOT_FOUND,
    FWP_E_SUBLAYER_NOT_FOUND, HANDLE, HLOCAL, LocalFree,
};
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FWP_ACTION_BLOCK, FWP_BYTE_BLOB, FWP_CONDITION_VALUE0, FWP_CONDITION_VALUE0_0, FWP_MATCH_EQUAL,
    FWP_MATCH_NOT_EQUAL, FWP_SECURITY_DESCRIPTOR_TYPE, FWP_SID, FWP_UINT8, FWP_VALUE0,
    FWP_VALUE0_0, FWPM_ACTION0, FWPM_CONDITION_ALE_PACKAGE_ID, FWPM_CONDITION_ALE_USER_ID,
    FWPM_DISPLAY_DATA0, FWPM_FILTER_CONDITION0, FWPM_FILTER_FLAG_CLEAR_ACTION_RIGHT,
    FWPM_FILTER_FLAG_PERSISTENT, FWPM_FILTER0, FWPM_LAYER_ALE_AUTH_CONNECT_V4,
    FWPM_LAYER_ALE_AUTH_CONNECT_V6, FWPM_PROVIDER_FLAG_PERSISTENT, FWPM_PROVIDER0,
    FWPM_SESSION_FLAG_DYNAMIC, FWPM_SESSION0, FWPM_SUBLAYER_FLAG_PERSISTENT, FWPM_SUBLAYER0,
    FwpmEngineClose0, FwpmEngineOpen0, FwpmFilterAdd0, FwpmFilterDeleteByKey0, FwpmFilterGetByKey0,
    FwpmFreeMemory0, FwpmProviderAdd0, FwpmProviderDeleteByKey0, FwpmSubLayerAdd0,
    FwpmSubLayerDeleteByKey0, FwpmTransactionAbort0, FwpmTransactionBegin0, FwpmTransactionCommit0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{GetSecurityDescriptorLength, PSECURITY_DESCRIPTOR};
use windows_sys::core::GUID;

use super::capability::{NO_NETWORK, capability_sid};
use super::sid::{Sid, wide};
use crate::launch::NetworkOp;

/// Finisher's WFP provider (frozen).
pub const PROVIDER: GUID = GUID::from_u128(0x0efa1e42_8ee6_4f26_ab81_cd7f642aead9);
/// Finisher's sublayer (frozen).
pub const SUBLAYER: GUID = GUID::from_u128(0x4c23d799_e49a_4072_9411_f9b1803b7a56);
/// The IPv4 block filter (frozen).
pub const FILTER_V4: GUID = GUID::from_u128(0x8d1803da_c7bf_4020_bf31_2d0159c3cdbc);
/// The IPv6 block filter (frozen).
pub const FILTER_V6: GUID = GUID::from_u128(0x9d3089ca_7ca4_4ae8_998e_66d4ff8589d1);

/// The sublayer's weight: the highest, so it is arbitrated before the system's sublayers.
const SUBLAYER_WEIGHT: u16 = 0xFFFF;
/// `RPC_C_AUTHN_WINNT`.
const AUTHN_WINNT: u32 = 10;
/// `FWP_ACTRL_MATCH_FILTER`: the access the user-id condition's descriptor grants.
const MATCH_FILTER: u32 = 0x1;

/// An open handle to the base filtering engine (closed on drop; a dynamic session's objects go
/// with it).
pub struct Engine(HANDLE);

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: our own open engine handle, closed once.
        unsafe { FwpmEngineClose0(self.0) };
    }
}

fn check(code: u32, what: &str) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!("{what}: 0x{code:08X}")))
    }
}

/// The WFP error code of `e` (`0x…` in its message), if it is one of ours.
pub fn code_of(e: &io::Error) -> Option<u32> {
    let s = e.to_string();
    let hex = s.rsplit("0x").next()?;
    u32::from_str_radix(hex.trim(), 16).ok()
}

/// Opens the engine; `dynamic`: every object added through it is removed when it closes.
pub fn open(dynamic: bool) -> io::Result<Engine> {
    let session = FWPM_SESSION0 {
        flags: if dynamic {
            FWPM_SESSION_FLAG_DYNAMIC
        } else {
            0
        },
        ..Default::default()
    };
    let mut h: HANDLE = null_mut();
    // SAFETY: a valid session and out-pointer; the local engine.
    check(
        unsafe { FwpmEngineOpen0(null(), AUTHN_WINNT, null(), &session, &mut h) },
        "FwpmEngineOpen0",
    )?;
    Ok(Engine(h))
}

/// A self-relative security descriptor (`LocalAlloc`'d, freed on drop).
struct Sd(PSECURITY_DESCRIPTOR);

impl Drop for Sd {
    fn drop(&mut self) {
        // SAFETY: allocated by the SDDL conversion, freed once.
        unsafe { LocalFree(self.0 as HLOCAL) };
    }
}

/// The user-id condition's descriptor: `MATCH_FILTER` to Everyone (the token's ordinary check)
/// and to the capability (the AppContainer check, which only a capability or package ACE passes).
fn match_descriptor(capability: &str) -> io::Result<Sd> {
    descriptor(&format!(
        "D:(A;;0x{MATCH_FILTER:x};;;WD)(A;;0x{MATCH_FILTER:x};;;{capability})"
    ))
}

/// The filters' own descriptor: full control to SYSTEM and Administrators, read to every
/// signed-in user, so a non-elevated `finisherd` can see whether they are there ([`installed`];
/// the engine's default answers a medium token `ERROR_ACCESS_DENIED` for a filter that exists).
const FILTER_SDDL: &str = "O:BAG:BAD:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;AU)";

fn descriptor(sddl: &str) -> io::Result<Sd> {
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: a NUL-terminated SDDL string and a valid out-pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(sddl).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(Sd(sd))
}

fn already(code: u32) -> bool {
    code == FWP_E_ALREADY_EXISTS as u32
}

fn gone(code: u32) -> bool {
    [
        FWP_E_FILTER_NOT_FOUND,
        FWP_E_SUBLAYER_NOT_FOUND,
        FWP_E_PROVIDER_NOT_FOUND,
    ]
    .iter()
    .any(|c| *c as u32 == code)
}

/// Adds the provider, the sublayer and both filters through `e` in one transaction (each
/// already there is kept: adding again is a no-op); `persistent`: they outlive the session and
/// a reboot. `capability`: the one a blocked container carries ([`NO_NETWORK`]).
pub fn add(e: &Engine, persistent: bool, capability: &str) -> io::Result<()> {
    // SAFETY: an open engine.
    check(
        unsafe { FwpmTransactionBegin0(e.0, 0) },
        "FwpmTransactionBegin0",
    )?;
    let r = add_in_transaction(e, persistent, capability);
    // SAFETY: the transaction this call began.
    match r {
        Ok(()) => check(
            unsafe { FwpmTransactionCommit0(e.0) },
            "FwpmTransactionCommit0",
        ),
        Err(err) => {
            unsafe { FwpmTransactionAbort0(e.0) };
            Err(err)
        }
    }
}

/// Whether the IPv4 filter exists through `e`, and if so whether it is persistent.
fn existing(e: &Engine) -> io::Result<Option<bool>> {
    let mut f: *mut FWPM_FILTER0 = null_mut();
    // SAFETY: an open engine and a valid out-pointer; the result is freed once.
    let c = unsafe { FwpmFilterGetByKey0(e.0, &FILTER_V4, &mut f) };
    if c == FWP_E_FILTER_NOT_FOUND as u32 {
        return Ok(None);
    }
    check(c, "FwpmFilterGetByKey0")?;
    // SAFETY: the engine filled `f` for this call.
    let persistent = unsafe { (*f).flags } & FWPM_FILTER_FLAG_PERSISTENT != 0;
    // SAFETY: allocated by the engine for this call.
    unsafe { FwpmFreeMemory0((&mut f as *mut *mut FWPM_FILTER0).cast()) };
    Ok(Some(persistent))
}

fn add_in_transaction(e: &Engine, persistent: bool, capability: &str) -> io::Result<()> {
    // The keys are shared by the installed filter and a probe's dynamic hold: adding the same
    // kind again is a no-op, mixing them is refused (an install would vanish with the hold's
    // session; a hold would measure the installed filter instead of its own).
    match existing(e)? {
        Some(p) if p == persistent => return Ok(()),
        Some(true) => {
            return Err(io::Error::other(
                "the filter is installed: uninstall it before a dynamic hold",
            ));
        }
        Some(false) => {
            return Err(io::Error::other(
                "a dynamic hold of the filter is active: end it before installing",
            ));
        }
        None => {}
    }
    let mut name = wide("Finisher");
    let mut about = wide("Finisher's sandbox: no network for containers without internetClient");
    let display = FWPM_DISPLAY_DATA0 {
        name: name.as_mut_ptr(),
        description: about.as_mut_ptr(),
    };
    let provider = FWPM_PROVIDER0 {
        providerKey: PROVIDER,
        displayData: display,
        flags: if persistent {
            FWPM_PROVIDER_FLAG_PERSISTENT
        } else {
            0
        },
        ..Default::default()
    };
    // SAFETY: an open engine inside its transaction; `provider` and its strings outlive the call.
    let c = unsafe { FwpmProviderAdd0(e.0, &provider, null_mut()) };
    if !already(c) {
        check(c, "FwpmProviderAdd0")?;
    }
    let mut provider_key = PROVIDER;
    let sublayer = FWPM_SUBLAYER0 {
        subLayerKey: SUBLAYER,
        displayData: display,
        flags: if persistent {
            FWPM_SUBLAYER_FLAG_PERSISTENT
        } else {
            0
        },
        providerKey: &mut provider_key,
        weight: SUBLAYER_WEIGHT,
        ..Default::default()
    };
    // SAFETY: as above.
    let c = unsafe { FwpmSubLayerAdd0(e.0, &sublayer, null_mut()) };
    if !already(c) {
        check(c, "FwpmSubLayerAdd0")?;
    }
    let sd = match_descriptor(&capability_sid(capability))?;
    let readable = descriptor(FILTER_SDDL)?;
    // SAFETY: a valid self-relative descriptor.
    let sd_len = unsafe { GetSecurityDescriptorLength(sd.0) };
    let mut sd_blob = FWP_BYTE_BLOB {
        size: sd_len,
        data: sd.0.cast(),
    };
    // The NULL SID: a token that is not an AppContainer has it as its package id.
    let null_sid = Sid::parse("S-1-0-0")?;
    let mut conditions = [
        FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_ALE_USER_ID,
            matchType: FWP_MATCH_EQUAL,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_SECURITY_DESCRIPTOR_TYPE,
                Anonymous: FWP_CONDITION_VALUE0_0 { sd: &mut sd_blob },
            },
        },
        FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_ALE_PACKAGE_ID,
            matchType: FWP_MATCH_NOT_EQUAL,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_SID,
                Anonymous: FWP_CONDITION_VALUE0_0 {
                    sid: null_sid.as_psid().cast(),
                },
            },
        },
    ];
    for (key, layer) in [
        (FILTER_V4, FWPM_LAYER_ALE_AUTH_CONNECT_V4),
        (FILTER_V6, FWPM_LAYER_ALE_AUTH_CONNECT_V6),
    ] {
        let filter = FWPM_FILTER0 {
            filterKey: key,
            displayData: display,
            // A hard block: no permit of a lower-weight sublayer overrides it.
            flags: FWPM_FILTER_FLAG_CLEAR_ACTION_RIGHT
                | if persistent {
                    FWPM_FILTER_FLAG_PERSISTENT
                } else {
                    0
                },
            providerKey: &mut provider_key,
            layerKey: layer,
            subLayerKey: SUBLAYER,
            weight: FWP_VALUE0 {
                r#type: FWP_UINT8,
                Anonymous: FWP_VALUE0_0 { uint8: 15 },
            },
            numFilterConditions: conditions.len() as u32,
            filterCondition: conditions.as_mut_ptr(),
            action: FWPM_ACTION0 {
                r#type: FWP_ACTION_BLOCK,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut id = 0u64;
        // SAFETY: as above; the conditions, descriptor and SID live until the loop ends.
        let c = unsafe { FwpmFilterAdd0(e.0, &filter, readable.0, &mut id) };
        if !already(c) {
            check(c, "FwpmFilterAdd0")?;
        }
    }
    Ok(())
}

/// The one-off elevated step: the persistent provider, sublayer and filters.
pub fn install() -> io::Result<()> {
    add(&open(false)?, true, NO_NETWORK)
}

/// Removes the filters, the sublayer and the provider (each already gone is fine).
pub fn uninstall() -> io::Result<()> {
    let e = open(false)?;
    // SAFETY: an open engine; keys by reference.
    unsafe {
        for (c, what) in [
            (
                FwpmFilterDeleteByKey0(e.0, &FILTER_V4),
                "FwpmFilterDeleteByKey0 v4",
            ),
            (
                FwpmFilterDeleteByKey0(e.0, &FILTER_V6),
                "FwpmFilterDeleteByKey0 v6",
            ),
            (
                FwpmSubLayerDeleteByKey0(e.0, &SUBLAYER),
                "FwpmSubLayerDeleteByKey0",
            ),
            (
                FwpmProviderDeleteByKey0(e.0, &PROVIDER),
                "FwpmProviderDeleteByKey0",
            ),
        ] {
            if !gone(c) {
                check(c, what)?;
            }
        }
    }
    Ok(())
}

/// The filters for `capability` ([`NO_NETWORK`] but in a probe's control), added in a dynamic
/// session: they last while the returned engine is open.
pub fn hold(capability: &str) -> io::Result<Engine> {
    let e = open(true)?;
    add(&e, false, capability)?;
    Ok(e)
}

/// Whether both filters are there (`Err`: the engine refused to say, e.g. access denied).
pub fn installed() -> io::Result<bool> {
    let e = open(false)?;
    let mut all = true;
    // A dynamic hold counts too (the probe's): the containers are filtered either way.
    for key in [FILTER_V4, FILTER_V6] {
        let mut f: *mut FWPM_FILTER0 = null_mut();
        // SAFETY: an open engine and a valid out-pointer; the result is freed once.
        let c = unsafe { FwpmFilterGetByKey0(e.0, &key, &mut f) };
        if c == FWP_E_FILTER_NOT_FOUND as u32 {
            all = false;
            continue;
        }
        check(c, "FwpmFilterGetByKey0")?;
        // SAFETY: allocated by the engine for this call.
        unsafe { FwpmFreeMemory0((&mut f as *mut *mut FWPM_FILTER0).cast()) };
    }
    Ok(all)
}

/// `fin-sandbox-exec --network <op>`: one JSON line, exit 0 on success, 1 on a refusal.
pub fn command(op: NetworkOp) -> i32 {
    let answer = |r: std::io::Result<serde_json::Value>| match r {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            println!(
                "{}",
                serde_json::json!({ "error": e.to_string(), "code": code_of(&e) })
            );
            1
        }
    };
    match op {
        NetworkOp::Install => answer(install().map(|()| serde_json::json!({ "installed": true }))),
        NetworkOp::Uninstall => {
            answer(uninstall().map(|()| serde_json::json!({ "installed": false })))
        }
        NetworkOp::Status => answer(installed().map(|i| serde_json::json!({ "installed": i }))),
        NetworkOp::Hold(secs) => {
            let held = match hold(NO_NETWORK) {
                Ok(e) => e,
                Err(e) => return answer(Err(e)),
            };
            // A process that is not a container must still connect (a wrong condition would
            // block the whole machine): checked at once, and the filter dropped if it cannot.
            if let Err(e) = outside_still_connects() {
                drop(held);
                return answer(Err(std::io::Error::other(format!(
                    "a non-container connection failed under the filter, dropped: {e}"
                ))));
            }
            println!("{}", serde_json::json!({ "held": secs }));
            std::thread::sleep(std::time::Duration::from_secs(u64::from(secs)));
            drop(held);
            0
        }
    }
}

/// A loopback connection from this process (not a container) to its own listener.
fn outside_still_connects() -> std::io::Result<()> {
    let l = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    std::net::TcpStream::connect_timeout(&l.local_addr()?, std::time::Duration::from_secs(3))
        .map(drop)
}
