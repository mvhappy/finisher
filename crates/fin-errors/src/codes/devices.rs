//! The devices feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "devices";

pub const CODES: &[Entry] = &[
    // Devices (5B Decision 33): the owner rejected a pairing; a device's proof, nonce, token or
    // ticket did not hold; a Host or Origin the listener does not serve; a revoked device; server
    // data copied or moved until the owner adopts or resets it; a client's pinned SPKI differs.
    Entry::open(F, "PAIRING_REJECTED", Denied),
    Entry::open(F, "DPOP_INVALID", Denied),
    Entry::open(F, "DPOP_NONCE", Denied),
    Entry::open(F, "TOKEN_EXPIRED", Denied),
    Entry::open(F, "TICKET_INVALID", Denied),
    Entry::open(F, "ORIGIN_REFUSED", Denied),
    Entry::open(F, "HOST_REFUSED", Denied),
    Entry::open(F, "DEVICE_REVOKED", Denied),
    Entry::open(F, "ENV_MOVED", Denied),
    Entry::open(F, "TLS_PIN_MISMATCH", Denied),
    // Devices and remote access (5B Decision 33): an expired offer; a non-loopback listener
    // without TLS; certificate files that do not hold; the secrets of another server data; a
    // wrapped secret store whose key does not open it.
    Entry::open(F, "PAIRING_EXPIRED", Validation),
    Entry::open(F, "LISTEN_NEEDS_TLS", Validation),
    Entry::open(F, "TLS_FILES_INVALID", Validation),
    Entry::open(F, "IDENTITY_MISMATCH", Validation),
    Entry::open(F, "SECRETS_KEY_INVALID", Validation),
    // Devices (5B Decision 33): an offer someone already redeemed; 64 live devices (revoke some).
    Entry::open(F, "PAIRING_USED", Conflict),
    Entry::open(F, "DEVICE_LIMIT", Conflict),
    // Too many WebSocket tickets at once (5A, review of Task 6): wait and retry.
    Entry::open(F, "TICKET_LIMIT", Unavailable),
    // Devices (5B Decision 13): too many pairing or token requests; wait for `Retry-After`.
    Entry::open(F, "PAIRING_RATE_LIMITED", Unavailable),
    Entry::open(F, "TOKEN_RATE_LIMITED", Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "DEVICE_TAG_COLLISION", Internal),
];
