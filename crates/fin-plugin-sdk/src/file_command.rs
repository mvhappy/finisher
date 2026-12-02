//! File command jobs (plan 8L Task 3; Decisions 3, 6 and 7): a `plugin.file` v1 run reaches
//! [`Plugin::file_commands`](crate::Plugin::file_commands) as a [`FileCall`] for a plugin with
//! [`Plugin::FILE_COMMANDS`](crate::Plugin::FILE_COMMANDS), in a cold process whose job has `in/`
//! (read) and `out/` (write) as the handles `in` and `out`.
//!
//! A handler reads its input from `in/<name>` ([`FileCall::read_input`]: the host staged it
//! before the process started, so the file is the run's declared size) and writes its
//! declared outputs to `out/` ([`FileCall::write_output`]: whole, synced, its size the declared
//! one). It answers the [`FileResult`] of its run's direction; the SDK checks that answer with
//! [`FileResult::check`] before it sends it, so a result of another direction, an export that
//! names no file, a name that is not plain or twice, or too many files is the plugin's error
//! here and never reaches the host's commit or placement. The command's `produces` are the
//! host's to hold, so the SDK checks an export's files against the types the export itself names;
//! the host checks them against the manifest's.
//!
//! **Errors.** A command the code lacks (its manifest names one) is [`FileCall::unknown`]:
//! `PLUGIN_PROTOCOL {reason: unknownFileCommand, command}`. A run without the input its direction
//! reads is `PLUGIN_PROTOCOL {reason: params}`; an input that is not the file the run declares
//! `{reason: size, file}`; an output that is not a plain name is `PLUGIN_OUTPUT_INVALID
//! {reason: name, file}`, one over [`MAX_EXPORT_BYTES`] `{reason: size, file, bytes, max}`.
//!
//! **Whole buffers.** `read_input` and `write_output` hold the whole file in memory. For a large
//! file, stream through [`Host::open`] (`"in"` / `"out"`) instead; a publish sends its input with
//! `net.fetch`'s `body: {in: "<name>"}` (Decision 7), never read into memory.
//!
//! **Grants.** A cold job grants directories, not files: `in/` (read) and `out/` (write) as the
//! handles `in` and `out`, so the process may open any name beneath them, not only the run's input
//! and declared outputs.

use fin_plugin_api::protocol::errors::codes::{PLUGIN_OUTPUT_INVALID, PLUGIN_PROTOCOL};
use fin_plugin_api::protocol::{
    FileInput, FileOutput, FileResult, FileRun, MAX_EXPORT_BYTES, PluginError, file_name_ok,
};
use serde::de::DeserializeOwned;

use crate::command::protocol;
use crate::host::Host;

/// One file command: the host-built [`FileRun`] (the command, its direction, the arguments, the
/// staged input and the snapshot the run reads).
#[derive(Debug, Clone, PartialEq)]
pub struct FileCall {
    pub run: FileRun,
}

impl From<FileRun> for FileCall {
    fn from(run: FileRun) -> FileCall {
        FileCall { run }
    }
}

impl FileCall {
    /// The command's name in the manifest (not the `plugin:<id>/` registry name).
    pub fn command(&self) -> &str {
        &self.run.command
    }

    /// The arguments as `T`. They passed the manifest schema already, so a failure here is the
    /// plugin's own type disagreeing with its schema: `PLUGIN_PROTOCOL {reason: args, message}`.
    pub fn args<T: DeserializeOwned>(&self) -> Result<T, PluginError> {
        serde_json::from_value(self.run.args.clone()).map_err(|e| {
            let message = format!("the arguments of {:?} do not decode: {e}", self.run.command);
            protocol("args", message.clone()).with("message", message)
        })
    }

    /// The answer to a command this plugin does not implement (its manifest names one its code
    /// lacks): `PLUGIN_PROTOCOL {reason: unknownFileCommand, command}`.
    pub fn unknown(&self) -> PluginError {
        unknown_file_command(&self.run.command)
    }

    /// The staged input (an import's and a publish's): `PLUGIN_PROTOCOL {reason: params}` for a
    /// run of an export, which carries none.
    pub fn input(&self) -> Result<&FileInput, PluginError> {
        self.run
            .input
            .as_ref()
            .ok_or_else(|| protocol("params", "the run carries no input file"))
    }

    /// The whole of the input, `in/<name>`: at most the run's declared size, exactly that size
    /// (the host copied it so before the process started). Another size is `PLUGIN_PROTOCOL
    /// {reason: size, file}`; the read's own refusals are [`Host::read_whole`]'s. The BLAKE3 the
    /// run declares is the host's: `in/` is the host's and mapped read-only, so it is not
    /// re-verified here.
    pub fn read_input(&self, host: &Host) -> Result<Vec<u8>, PluginError> {
        let input = self.input()?;
        if !file_name_ok(&input.name) {
            return Err(protocol("params", "the input's name is not a plain name"));
        }
        let bytes = host.read_whole("in", &input.name, input.bytes)?;
        if bytes.len() as u64 != input.bytes {
            return Err(input_error("size", &input.name));
        }
        Ok(bytes)
    }

    /// Writes `out/<name>` whole and syncs it (an earlier attempt's file, a link included, is
    /// replaced, as [`Host::write_output`]'s), and describes it for an export's result: its
    /// type and its size, the declared one. `name` is a plain output name
    /// ([`file_name_ok`]); at most [`MAX_EXPORT_BYTES`].
    pub fn write_output(
        &self,
        host: &Host,
        name: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<FileOutput, PluginError> {
        if !file_name_ok(name) {
            return Err(output_error(
                "name",
                name,
                format!("{name:?} is not a plain output name"),
            ));
        }
        let len = bytes.len() as u64;
        if len > MAX_EXPORT_BYTES {
            return Err(output_error(
                "size",
                name,
                format!("an output of {len} bytes passes {MAX_EXPORT_BYTES}"),
            )
            .with("bytes", len)
            .with("max", MAX_EXPORT_BYTES));
        }
        host.write_whole(name, bytes)?;
        Ok(FileOutput {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            bytes: len,
        })
    }
}

/// [`FileCall::unknown`] for the command `name`.
pub fn unknown_file_command(name: &str) -> PluginError {
    protocol(
        "unknownFileCommand",
        format!("the plugin does not implement the file command {name:?}"),
    )
    .with("command", name)
}

/// The SDK's check of a handler's answer before it is sent: `out` fits `run`
/// ([`FileResult::check`]), an export's files against the types they name themselves.
pub(crate) fn check_result(out: &FileResult, run: &FileRun) -> Result<(), PluginError> {
    let produces: Vec<String> = match out {
        FileResult::Export { files } => files.iter().map(|f| f.media_type.clone()).collect(),
        _ => Vec::new(),
    };
    out.check(run, &produces)
}

fn input_error(reason: &str, file: &str) -> PluginError {
    PluginError::new(
        PLUGIN_PROTOCOL,
        format!("the input {file:?} is not the file the run declares: {reason}"),
    )
    .with("reason", reason)
    .with("file", file)
}

fn output_error(reason: &str, file: &str, message: String) -> PluginError {
    PluginError::new(PLUGIN_OUTPUT_INVALID, message)
        .with("reason", reason)
        .with("file", file)
}
