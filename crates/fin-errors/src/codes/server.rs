//! The server feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4e (`server/host.rs`, `server/calls.rs`).
//! `INVALID_REQUEST` and the codes every site raises with `{}` stay `Open` (see their rows).

use crate::Class::*;
use crate::Entry;

#[path = "server/calls.rs"]
mod calls;
#[path = "server/host.rs"]
mod host;
pub use calls::*;
pub use host::*;

const F: &str = "server";

pub const CODES: &[Entry] = &[
    Entry::typed::<ServerDataUnsafe>(F, Validation),
    // Server or project data off a known local filesystem (review #4, `fin_store::locality`).
    Entry::typed::<ServerDataNotLocal>(F, Validation),
    Entry::typed::<IdemKeyReused>(F, Validation),
    // A frame the server could not take: not JSON, an unknown RPC, a payload its schema refuses
    // (5A Decision 13). `details.reason` names the refusal. A paper edit's (8C Task 19,
    // `compose::paper_edit`; `fin transcript cut|keep`, Task 20a; #724): with the `item`,
    // `linkedEdge` (a split or trim leaving under a frame of an item on a followed track),
    // `linkedKind {kind}` (a caption that would have to be split), `transitionAtCut` (with
    // `transition` and `track`: a transition the edit would drop); `cutUnderFrame` (`words`,
    // `timeline`: a removal under a frame, off an off-grid clip's edge); the closes it sends
    // add `TRACK_LOCKED`, `OVERWRITE_SPLITS_ITEM` and `INVALID_RANGE`. `keep` naming no words
    // has no reason (`clip`). `analysis.get`: `cursor` past the transcript's items (`field`,
    // `reason: outOfRange`, `count`).
    // Stays `Open` (Task 4e): every feature raises it, at some 235 sites with some 90 keys and no
    // shared shape, and the plugin host's refusals spread their callers' details into it
    // (`{method, ...details}`); typing it means a code per feature, not one closed row.
    Entry::open(F, "INVALID_REQUEST", Validation),
    Entry::typed::<AlreadyExists>(F, Validation),
    // The secret store (7A Task 5): no key with that id; a value it will not store (empty,
    // too long, not text); a store file that does not parse; a store folder or file that is not
    // private (`details.reason`).
    Entry::typed::<SecretNotFound>(F, Validation),
    Entry::typed::<SecretInvalid>(F, Validation),
    Entry::typed::<SecretCorrupt>(F, Validation),
    Entry::typed::<SecretStoreUnsafe>(F, Validation),
    // `diagnostics.record` refused an event (plan D, Decision 33): seen only by direct callers.
    Entry::typed::<EventKindUnknown>(F, Validation),
    Entry::typed::<EventInvalid>(F, Validation),
    Entry::typed::<EventTooLarge>(F, Validation),
    // Another live server uses this server's id: nothing is allocated until the next open
    // renews it (spec 4 §4.9.1).
    Entry::typed::<ServerIdShared>(F, Conflict),
    Entry::typed::<FrameTooLarge>(F, Usage),
    Entry::typed::<ServerUnavailable>(F, Unavailable),
    Entry::typed::<ServerRunning>(F, Unavailable),
    Entry::typed::<ServerStartFailed>(F, Unavailable),
    Entry::typed::<ServerTimeout>(F, Unavailable),
    Entry::typed::<EngineClosed>(F, Unavailable),
    Entry::typed::<EngineBusy>(F, Unavailable),
    // Stays `Open` (Task 4e): every site sends `{}`, and the Effect generator has no form for an
    // empty closed object.
    Entry::open(F, "SERVER_SHUTTING_DOWN", Unavailable),
    Entry::typed::<Cancelled>(F, Unavailable),
    // The server's control database (`control.db`) was locked past its busy timeout.
    Entry::typed::<ControlDbBusy>(F, Unavailable),
    // `fin fonts fetch` could not download a font (`details.reason`, `details.retryAt`); in
    // other replies it is a warning, not an error.
    Entry::typed::<FontFetchFailed>(F, Unavailable),
    // The font cache or catalog is unusable, so `fin fonts …` can fetch nothing until it is
    // repaired; in other replies it is a warning that never blocks edits.
    Entry::typed::<FontsDamaged>(F, Unavailable),
    // `fin diagnostics …` (plan D, Decision 33): the journal is suspended or the server data is
    // unwritable; `settings.json` does not parse (or its `privacy` section breaks the journal's
    // rules) and a consent change would overwrite it; the consent change could not be written
    // (the file is unchanged). Each `fix` names the reason.
    Entry::typed::<JournalUnavailable>(F, Unavailable),
    Entry::typed::<SettingsInvalid>(F, Unavailable),
    Entry::typed::<SettingsWriteFailed>(F, Unavailable),
    Entry::typed::<TooManyWatches>(F, Unavailable),
    // A watcher fell too far behind its stream and was dropped. Not the agent's alone:
    // `agent.watch`, `jobs.watch`, the hubs and the project events all raise it, each with its
    // own details, so Task 4 gives it one shared details type for every stream.
    Entry::typed::<WatchLagging>(F, Unavailable),
    Entry::typed::<ClockSuspect>(F, Unavailable),
    // A client and server whose protocol versions do not meet (the handshake, the console).
    // Raised before the catalogue knew it; admitted untyped (#323), typed in Task 4e.
    Entry::typed::<ProtocolMismatch>(F, Internal),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6); another class is a listed break (D39).
    Entry::typed::<ControlDbTooNew>(F, Internal),
    // `DEFECT` stays `Open` (Task 4e): the console's details are the Effect `cause` it failed
    // with, any JSON. `ERROR_BROKEN_PIPE`, `JOURNAL_BUSY`, `JOURNAL_TIMEOUT`, `PIPE_BUSY`,
    // `PIPE_NOT_FOUND` and `INVALID_SID` stay `Open`: every site sends `{}` (as above).
    Entry::open(F, "DEFECT", Internal),
    Entry::open(F, "ERROR_BROKEN_PIPE", Internal),
    Entry::typed::<InvalidArgs>(F, Internal),
    Entry::open(F, "JOURNAL_BUSY", Internal),
    Entry::open(F, "JOURNAL_TIMEOUT", Internal),
    Entry::typed::<KeyFileInvalid>(F, Internal),
    Entry::open(F, "PIPE_BUSY", Internal),
    Entry::open(F, "PIPE_NOT_FOUND", Internal),
    Entry::typed::<PipeSquatted>(F, Internal),
    Entry::typed::<PipeUnsupported>(F, Internal),
    Entry::typed::<SecretsFileStore>(F, Internal),
    Entry::typed::<SecretsKeychainUnavailable>(F, Internal),
    Entry::typed::<SocketPathTooLong>(F, Internal),
    // Found by the wider scan (#100 review): a private file (a credential, a hook's secret) whose
    // folder or file is not private (fin-node `private_file`); a named pipe's security
    // descriptor that does not parse (Windows). `internal`, as raised.
    Entry::typed::<PrivateFileUnsafe>(F, Internal),
    Entry::open(F, "INVALID_SID", Internal),
];
