//! A `plugin.file` v1 job's params and answer (fc §3.11; plan 8L Decisions 3, 6 and 7): one cold
//! kind for the three directions of a file command.
//!
//! The host builds [`FileRun`] and the engine validates every submit with it and
//! [`FileRun::check`] (fin-node's `plugin_params.rs`), so it refuses unknown fields (a new field
//! is a new kind version) and carries, per direction, exactly what that direction reads: an
//! import its `input` (staged in `in/<name>`) and the `snapshot` held at submit, an export the
//! `snapshot` only, a publish the `input` only. The plugin answers [`FileResult`], which the host
//! decodes (refusing unknown fields) and checks with [`FileResult::check`] against the run and
//! the command's `produces` before it commits, places or reports anything.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::command::CommandOut;
use super::errors::{PluginError, codes};
use crate::manifest::{FileDirection, RESERVED_DEVICE_NAMES};
use crate::media_types;

/// The job kind of a file command (`<family>.<kind>`, as `plugin.analyze`).
pub const FILE_KIND: &str = "plugin.file";
/// The version of [`FILE_KIND`]'s params and answer.
pub const FILE_KIND_VERSION: u32 = 1;
/// The longest input or output file name, in bytes ([`file_name_ok`]).
pub const MAX_FILE_NAME_BYTES: usize = 128;
/// The largest input an import or a publish stages (Decision 4: 2 GiB; the host refuses a
/// larger source `FILE_INPUT_TOO_LARGE {max}` before it builds the run).
pub const MAX_FILE_INPUT_BYTES: u64 = 2 << 30;
/// The most files one export answers (Decision 6).
pub const MAX_EXPORT_FILES: usize = 16;
/// The most bytes one export's files hold together (Decision 6: 1 GiB).
pub const MAX_EXPORT_BYTES: u64 = 1 << 30;
/// The most bytes a publish receipt's text holds, `url`, `id` and `message` together (4 KiB).
pub const MAX_RECEIPT_TEXT_BYTES: usize = 4096;

/// Whether a publish receipt's `url` is one a host UI may render as a link: `https://` (lower
/// case); an authority that is a non-empty host and at most a numeric port, with no userinfo
/// (`user@`); and no whitespace, control, invisible or bidi character or backslash anywhere, so
/// no `javascript:`, `data:`, `file:` or look-alike reaches a client. The plugin SDK's
/// `receiptUrlOk` is the same rule.
pub fn receipt_url_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let Some((h, after)) = v6.split_once(']') else {
            return false;
        };
        match (after, after.strip_prefix(':')) {
            ("", _) => (h, None),
            (_, Some(p)) => (h, Some(p)),
            _ => return false,
        }
    } else {
        let (h, p) = match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if h.contains(['[', ']']) {
            return false;
        }
        (h, p)
    };
    let port_ok = port.is_none_or(|p| {
        !p.is_empty()
            && p.len() <= 5
            && p.bytes().all(|b| b.is_ascii_digit())
            && p.parse::<u32>().is_ok_and(|n| n <= 65535)
    });
    // An IPv6 literal is hex digits, colons and dots; a name has no percent escape.
    let host_ok = if authority.starts_with('[') {
        host.contains(':')
            && host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
    } else {
        !host.is_empty() && !host.contains('%')
    };
    host_ok && !authority.contains('@') && port_ok && !url.chars().any(refused_in_url)
}

/// Whitespace, control characters, the invisible and bidi format characters, and `\\`.
fn refused_in_url(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || c == '\\'
        || matches!(c, '\u{AD}' | '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

/// The file the host staged in this job's `in/` before the process started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileInput {
    /// The file's name in `in/` ([`file_name_ok`]); its extension is `mediaType`'s.
    pub name: String,
    /// Its type, a row of the host's table that the command `accepts`.
    pub media_type: String,
    /// Its size as staged, at most [`MAX_FILE_INPUT_BYTES`].
    pub bytes: u64,
    /// BLAKE3 of its bytes as staged, 64 lower-case hex digits.
    pub blake3: String,
}

/// The branch state the run reads, held by the host from submit to the job's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileSnapshot {
    pub project: String,
    pub branch: String,
    pub rev: u64,
    /// The host's handle on the snapshot it held at submit (opaque to plugins, as
    /// `CommandRun.snapshot`): every `project.snapshot` page of this job is that snapshot's.
    pub held: String,
}

/// A `plugin.file` v1 job's params.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileRun {
    /// The file command's name in the manifest (not the `plugin:<id>/` registry name).
    pub command: String,
    pub direction: FileDirection,
    /// The arguments, checked by the host against the command's `args` schema.
    pub args: Value,
    /// Import and publish only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<FileInput>,
    /// Import and export only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<FileSnapshot>,
}

impl FileRun {
    /// The fields match the direction and the input is well formed; `Err` says which rule
    /// failed (the engine's submit error; the host built the params, so no plugin text).
    pub fn check(&self) -> Result<(), String> {
        let (needs_input, needs_snapshot) = match self.direction {
            FileDirection::Import => (true, true),
            FileDirection::Export => (false, true),
            FileDirection::Publish => (true, false),
        };
        let d = direction_name(self.direction);
        match (needs_input, &self.input) {
            (true, None) => return Err(format!("a {d} run needs input")),
            (false, Some(_)) => return Err(format!("a {d} run carries no input")),
            _ => {}
        }
        match (needs_snapshot, &self.snapshot) {
            (true, None) => return Err(format!("a {d} run needs snapshot")),
            (false, Some(_)) => return Err(format!("a {d} run carries no snapshot")),
            _ => {}
        }
        if let Some(i) = &self.input {
            if !file_name_ok(&i.name) {
                return Err("input.name is not [A-Za-z0-9._-]{1,128}".into());
            }
            if !media_types::is_media_type(&i.media_type) {
                return Err("input.mediaType is not in the host's table".into());
            }
            if type_of_name(&i.name) != Some(i.media_type.as_str()) {
                return Err("input.name's extension is not input.mediaType's".into());
            }
            if i.bytes > MAX_FILE_INPUT_BYTES {
                return Err(format!("input.bytes is over {MAX_FILE_INPUT_BYTES}"));
            }
            if !hex64(&i.blake3) {
                return Err("input.blake3 is not 64 lower-case hex digits".into());
            }
        }
        Ok(())
    }
}

/// An import's transaction: fin-core ops, read and committed exactly as a command's
/// `CommandOut::Tx` (Decision 5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileTx {
    pub ops: Vec<fin_core::Op>,
    /// As `CommandOut::Tx.schemaVersion`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    /// As `CommandOut::Tx.minSchemaVersion`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_schema_version: Option<u32>,
}

impl FileTx {
    /// This transaction as the command result the host's commit path reads.
    pub fn into_command_out(self) -> CommandOut {
        CommandOut::Tx {
            ops: self.ops,
            schema_version: self.schema_version,
            min_schema_version: self.min_schema_version,
        }
    }
}

/// One file an export wrote to its `out/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileOutput {
    /// A plain name in `out/` ([`file_name_ok`]) with an extension of `mediaType`.
    pub name: String,
    /// One of the command's `produces`.
    pub media_type: String,
    /// The file's size, as written through the SDK's declared-size writer.
    pub bytes: u64,
}

/// What a publish target answered: data shown to the invoker (scrubbed for agents, M2).
// Read from a JSON object only (the `Deserialize` below): serde would take a struct from an
// array too, `[]` an empty receipt.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl<'de> Deserialize<'de> for FileReceipt {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Fields {
            #[serde(default)]
            url: Option<String>,
            #[serde(default)]
            id: Option<String>,
            #[serde(default)]
            message: Option<String>,
        }
        // A map only (no `visit_seq`), read field by field so a repeated key stays an error for a
        // raw-JSON reader. The worker wire and the host parse to a value first (the last of a
        // repeated key wins), so there the value checked is the one used.
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = Fields;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a receipt object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Fields, A::Error> {
                Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))
            }
        }
        let f = d.deserialize_map(Object)?;
        Ok(FileReceipt {
            url: f.url,
            id: f.id,
            message: f.message,
        })
    }
}

/// Where the host placed an export's file (Decision 6), as `fin_media::jobs::ExportFile` names
/// an export's: inside the project folder by its project-relative `path` (`/`-separated),
/// outside it (a person's `--out`) by its file `name` only, never a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilePlacedAt {
    pub external: bool,
    /// The file name, when `external`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The project-relative path, when not `external`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// One file of an export, as placed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilePlaced {
    /// Its name in `out/`, as the plugin declared it.
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    /// Where it lies now: `<name>`, or `<stem>-<n>.<ext>` when that name was taken.
    pub placed: FilePlacedAt,
}

/// The host's answer to an export (Decision 6): its files as placed, in the plugin's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileExported {
    pub files: Vec<FilePlaced>,
}

/// A `plugin.file` v1 job's answer, one per direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "direction",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FileResult {
    Import { tx: FileTx },
    Export { files: Vec<FileOutput> },
    Publish { receipt: FileReceipt },
}

impl FileResult {
    /// The answer fits `run` (its direction) and, for an export, the command's `produces` (each
    /// file's type is one of them and its name's extension that type's) and Decision 6's
    /// limits; a receipt is at most [`MAX_RECEIPT_TEXT_BYTES`] and its `url` passes
    /// [`receipt_url_ok`]. `Err` is the host's refusal:
    /// `FILE_OUTPUT_INVALID {file, reason}` for an export's file, otherwise
    /// `PLUGIN_OUTPUT_INVALID {reason: schema, rule}`; no message repeats the plugin's text.
    pub fn check(&self, run: &FileRun, produces: &[String]) -> Result<(), PluginError> {
        if self.direction() != run.direction {
            return Err(schema(
                "direction",
                "the file command answered a result of another direction than its run's",
            ));
        }
        match self {
            FileResult::Import { .. } => Ok(()),
            FileResult::Export { files } => check_export(files, produces),
            FileResult::Publish { receipt } => {
                let text = [&receipt.url, &receipt.id, &receipt.message]
                    .iter()
                    .filter_map(|t| t.as_ref())
                    .map(|t| t.len())
                    .sum::<usize>();
                if text > MAX_RECEIPT_TEXT_BYTES {
                    return Err(schema(
                        "receipt",
                        "the publish target's receipt is over 4 KiB of text",
                    ));
                }
                if receipt.url.as_deref().is_some_and(|u| !receipt_url_ok(u)) {
                    return Err(schema(
                        "receiptUrl",
                        "the publish target's receipt url is not an https link",
                    ));
                }
                Ok(())
            }
        }
    }

    /// The host's read of a job's answer: `json` decoded as a [`FileResult`] (unknown fields
    /// refused), then [`FileResult::check`]ed. A decode failure is `PLUGIN_OUTPUT_INVALID
    /// {reason: schema, rule: decode}` with a fixed message: serde's text would repeat the
    /// plugin's.
    pub fn decode_checked(
        json: &str,
        run: &FileRun,
        produces: &[String],
    ) -> Result<FileResult, PluginError> {
        let r: FileResult = serde_json::from_str(json).map_err(|_| {
            schema(
                "decode",
                "the file command's result is not a plugin.file v1 result",
            )
        })?;
        r.check(run, produces)?;
        Ok(r)
    }

    /// The direction this answer is of.
    pub fn direction(&self) -> FileDirection {
        match self {
            FileResult::Import { .. } => FileDirection::Import,
            FileResult::Export { .. } => FileDirection::Export,
            FileResult::Publish { .. } => FileDirection::Publish,
        }
    }
}

/// Decision 6 over an export's declared files, in order: the first refused names the rule.
fn check_export(files: &[FileOutput], produces: &[String]) -> Result<(), PluginError> {
    if files.is_empty() {
        return Err(schema("files", "the export answered no file"));
    }
    let mut seen: Vec<String> = Vec::with_capacity(files.len());
    let mut total: u64 = 0;
    for (i, f) in files.iter().enumerate() {
        if !file_name_ok(&f.name) {
            // Not a plain name: named by its place, never echoed.
            return Err(output(&format!("#{i}"), "name"));
        }
        if i >= MAX_EXPORT_FILES {
            return Err(output(&f.name, "tooMany"));
        }
        let declared = produces.contains(&f.media_type);
        if !declared || type_of_name(&f.name) != Some(f.media_type.as_str()) {
            return Err(output(&f.name, "extension"));
        }
        let folded = f.name.to_ascii_lowercase();
        if seen.contains(&folded) {
            return Err(output(&f.name, "duplicate"));
        }
        seen.push(folded);
        total = match total.checked_add(f.bytes) {
            Some(t) if t <= MAX_EXPORT_BYTES => t,
            _ => return Err(output(&f.name, "tooLarge")),
        };
    }
    Ok(())
}

/// `PLUGIN_OUTPUT_INVALID {reason: schema, rule}`.
fn schema(rule: &str, message: &str) -> PluginError {
    PluginError::new(codes::PLUGIN_OUTPUT_INVALID, message)
        .with("reason", "schema")
        .with("rule", rule)
}

/// `FILE_OUTPUT_INVALID {file, reason}` (`file` a plain name or `#<index>`).
fn output(file: &str, reason: &str) -> PluginError {
    PluginError::new(
        codes::FILE_OUTPUT_INVALID,
        "an output of the export is not what the host accepts",
    )
    .with("file", file)
    .with("reason", reason)
}

fn direction_name(d: FileDirection) -> &'static str {
    match d {
        FileDirection::Import => "import",
        FileDirection::Export => "export",
        FileDirection::Publish => "publish",
    }
}

/// The media type of `name`'s extension (compared lower-case), when the table has it.
fn type_of_name(name: &str) -> Option<&'static str> {
    let (_, ext) = name.rsplit_once('.')?;
    media_types::type_of_extension(&ext.to_ascii_lowercase())
}

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An input or output file name: `[A-Za-z0-9._-]{1,128}`, not starting with `.` (no hidden
/// file, so never `.` or `..`), not ending in `.`, and not a Windows device name with or
/// without an extension.
pub fn file_name_ok(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("");
    !s.is_empty()
        && !s.starts_with('.')
        && s.len() <= MAX_FILE_NAME_BYTES
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && !s.ends_with('.')
        && !RESERVED_DEVICE_NAMES
            .iter()
            .any(|d| d.eq_ignore_ascii_case(stem))
}
