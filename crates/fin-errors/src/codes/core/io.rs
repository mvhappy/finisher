//! The details of the core feature's codes raised outside the kernel (#323 Task 4a): file and
//! path failures in the crates and the server, and the preview's argument refusals.

use fin_core::details_type;

details_type! {
    /// `IO_ERROR`: a file or folder failed underneath. The `path` (or the job directory's
    /// `file`), what was done (`op`, a job directory's `step`, a credential file's
    /// `credentialId` and whether it was `revoked`), why (`reason`: the I/O error kind, a policy;
    /// `cause`: the errno code; `problem` or `problems`), and a staged font's `key` or `asset`.
    "IO_ERROR" IoError {} ? {
        path: String,
        file: String,
        op: String,
        step: String,
        reason: String,
        cause: String,
        problem: String,
        problems: Vec<String>,
        key: String,
        credential_id: String,
        revoked: bool,
        line: u64,
        job: String,
        asset: String,
        fix: String,
    }
}

details_type! {
    /// `INVALID_PATH`: a path that is relative or has `.`/`..` segments (`field`, `path`), one
    /// outside a library's root, or a name the confined media worker cannot be granted (`reason:
    /// notUtf8`); a library job's item names its `library`. The library's own path checks send
    /// `{}`.
    "INVALID_PATH" InvalidPath {} ? {
        path: String,
        field: String,
        reason: String,
        library: String,
        line: u64,
        job: String,
        asset: String,
        fix: String,
    }
}

details_type! {
    /// `INVALID_ARGUMENT` (the preview): a seek past the mixer's samples (`sample`), a byte range
    /// that is none (`from`, `to`), a mixer call that refused its arguments (`call`, `status`);
    /// the worklet's own check sends `{}`. The compositor binding (6F Task 8) names the argument
    /// it refused (`field`: `canvasFormat` or `colour` with its `value`, `rgba` with the
    /// `expected` and `actual` byte counts, `planJson`). Raised in `fin-compositor` too (6F Task 9's
    /// canvas output), so a media job can end with it: `job`, `asset` and `fix` are relayed.
    "INVALID_ARGUMENT" InvalidArgument {} ? {
        sample: f64,
        from: f64,
        to: f64,
        call: String,
        status: f64,
        field: String,
        value: String,
        expected: u64,
        actual: u64,
        job: String,
        asset: String,
        fix: String,
    }
}
