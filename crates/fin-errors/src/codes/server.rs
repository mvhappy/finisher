//! The server feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use crate::Class::*;
use crate::Entry;

const F: &str = "server";

pub const CODES: &[Entry] = &[
    Entry::open(F, "SERVER_DATA_UNSAFE", Validation),
    // Server or project data off a known local filesystem (review #4, `fin_store::locality`).
    Entry::open(F, "SERVER_DATA_NOT_LOCAL", Validation),
    Entry::open(F, "IDEM_KEY_REUSED", Validation),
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
    Entry::open(F, "INVALID_REQUEST", Validation),
    Entry::open(F, "ALREADY_EXISTS", Validation),
    // The secret store (7A Task 5): no key with that id; a value it will not store (empty,
    // too long, not text); a store file that does not parse; a store folder or file that is not
    // private (`details.reason`).
    Entry::open(F, "SECRET_NOT_FOUND", Validation),
    Entry::open(F, "SECRET_INVALID", Validation),
    Entry::open(F, "SECRET_CORRUPT", Validation),
    Entry::open(F, "SECRET_STORE_UNSAFE", Validation),
    // `diagnostics.record` refused an event (plan D, Decision 33): seen only by direct callers.
    Entry::open(F, "EVENT_KIND_UNKNOWN", Validation),
    Entry::open(F, "EVENT_INVALID", Validation),
    Entry::open(F, "EVENT_TOO_LARGE", Validation),
    // Another live server uses this server's id: nothing is allocated until the next open
    // renews it (spec 4 §4.9.1).
    Entry::open(F, "SERVER_ID_SHARED", Conflict),
    Entry::open(F, "FRAME_TOO_LARGE", Usage),
    Entry::open(F, "SERVER_UNAVAILABLE", Unavailable),
    Entry::open(F, "SERVER_RUNNING", Unavailable),
    Entry::open(F, "SERVER_START_FAILED", Unavailable),
    Entry::open(F, "SERVER_TIMEOUT", Unavailable),
    Entry::open(F, "ENGINE_CLOSED", Unavailable),
    Entry::open(F, "ENGINE_BUSY", Unavailable),
    Entry::open(F, "SERVER_SHUTTING_DOWN", Unavailable),
    Entry::open(F, "CANCELLED", Unavailable),
    // The server's control database (`control.db`) was locked past its busy timeout.
    Entry::open(F, "CONTROL_DB_BUSY", Unavailable),
    // `fin fonts fetch` could not download a font (`details.reason`, `details.retryAt`); in
    // other replies it is a warning, not an error.
    Entry::open(F, "FONT_FETCH_FAILED", Unavailable),
    // The font cache or catalog is unusable, so `fin fonts …` can fetch nothing until it is
    // repaired; in other replies it is a warning that never blocks edits.
    Entry::open(F, "FONTS_DAMAGED", Unavailable),
    // `fin diagnostics …` (plan D, Decision 33): the journal is suspended or the server data is
    // unwritable; `settings.json` does not parse (or its `privacy` section breaks the journal's
    // rules) and a consent change would overwrite it; the consent change could not be written
    // (the file is unchanged). Each `fix` names the reason.
    Entry::open(F, "JOURNAL_UNAVAILABLE", Unavailable),
    Entry::open(F, "SETTINGS_INVALID", Unavailable),
    Entry::open(F, "SETTINGS_WRITE_FAILED", Unavailable),
    Entry::open(F, "TOO_MANY_WATCHES", Unavailable),
    // A watcher fell too far behind its stream and was dropped. Not the agent's alone:
    // `agent.watch`, `jobs.watch`, the hubs and the project events all raise it, each with its
    // own details, so Task 4 gives it one shared details type for every stream.
    Entry::open(F, "WATCH_LAGGING", Unavailable),
    Entry::open(F, "CLOCK_SUSPECT", Unavailable),
    // A client and server whose protocol versions do not meet (the handshake, the console).
    // Raised before the catalogue knew it; admitted untyped (#323).
    Entry::open(F, "PROTOCOL_MISMATCH", Internal),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "CONTROL_DB_TOO_NEW", Internal),
    Entry::open(F, "DEFECT", Internal),
    Entry::open(F, "ERROR_BROKEN_PIPE", Internal),
    Entry::open(F, "INVALID_ARGS", Internal),
    Entry::open(F, "JOURNAL_BUSY", Internal),
    Entry::open(F, "JOURNAL_TIMEOUT", Internal),
    Entry::open(F, "KEY_FILE_INVALID", Internal),
    Entry::open(F, "PIPE_BUSY", Internal),
    Entry::open(F, "PIPE_NOT_FOUND", Internal),
    Entry::open(F, "PIPE_SQUATTED", Internal),
    Entry::open(F, "PIPE_UNSUPPORTED", Internal),
    Entry::open(F, "SECRETS_FILE_STORE", Internal),
    Entry::open(F, "SECRETS_KEYCHAIN_UNAVAILABLE", Internal),
    Entry::open(F, "SOCKET_PATH_TOO_LONG", Internal),
    // Found by the wider scan (#100 review): a private file (a credential, a hook's secret) whose
    // folder or file is not private (fin-node `private_file`); a named pipe's security
    // descriptor that does not parse (Windows). `internal`, as raised.
    Entry::open(F, "PRIVATE_FILE_UNSAFE", Internal),
    Entry::open(F, "INVALID_SID", Internal),
];
