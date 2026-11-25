//! The 4C settings, caption, style, eval and fonts commands' registry entries (plan 4C Task
//! 24), listed after the structural edits in [`crate::registry::commands`].

use crate::commands::caption::out as s;
use crate::commands::edit::out::WriteOutput;
use crate::commands::{
    cache, caption, diagnostics, effect, eval, fonts, keyframe, mask, project, server, style, track,
};
use crate::registry::{Command, one_of, schema_of};
use crate::registry_output::{Output, lines_of, output_of, read_output_of, read_output_with_rev};

const fn cmd(
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    write: bool,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        name,
        group,
        args,
        summary,
        write,
        mutates: write,
        composable: write,
        schema,
        id: None,
        aliases: &[],
        output: Output::Untyped,
    }
}

/// A composable write answering [`WriteOutput`] with `R` its `resolved` part.
const fn edit<R: serde::de::DeserializeOwned + schemars::JsonSchema>(
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        output: output_of::<WriteOutput<R>>(),
        ..cmd(name, group, args, summary, true, schema)
    }
}

/// A command that is no project write but changes something (`mutates`, D4).
const fn act(
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        mutates: true,
        ..cmd(name, group, args, summary, false, schema)
    }
}

pub const SETTINGS_COMMANDS: &[Command] = &[
    edit::<s::ParamSet>(
        "param.set",
        "param",
        "<i> <path> (<value>|--reset)",
        "set an item setting (fin schema param --scope item; effects.<fx>.<p>, slots.<id>)",
        || one_of(schema_of::<track::SetArgs>("param.set"), "value", "reset"),
    ),
    edit::<s::KeyframeSet>(
        "keyframe.set",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN> [--at <time>]) <value> [--interp hold|linear|ease|easeIn|easeOut|easeInOut|bezier:x1,y1,x2,y2]",
        "set a keyframe by time or id; --key with --at moves it (--at is item-relative; linear by default)",
        || schema_of::<keyframe::SetArgs>("keyframe.set"),
    ),
    edit::<s::KeyframeRemove>(
        "keyframe.remove",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN>)",
        "remove a keyframe by time or id",
        || schema_of::<keyframe::RemoveArgs>("keyframe.remove"),
    ),
    edit::<s::EffectAdd>(
        "effect.add",
        "effect",
        "<i> <colorAdjust|lut|blur|eq|compressor|gate|deEsser> [--index <n>] [--set p=v]...",
        "add an effect to an item; binds $fx",
        || schema_of::<effect::AddArgs>("effect.add"),
    ),
    edit::<s::EffectRemove>(
        "effect.remove",
        "effect",
        "<i> <fxN>",
        "remove an effect",
        || schema_of::<effect::RemoveArgs>("effect.remove"),
    ),
    edit::<s::EffectMove>(
        "effect.move",
        "effect",
        "<i> <fxN> --index <n>",
        "reorder an item's effects",
        || schema_of::<effect::MoveArgs>("effect.move"),
    ),
    edit::<s::MaskSet>(
        "mask.set",
        "mask",
        "<i> --matte <aN> [--feather <px>] [--choke <px>] [--invert]",
        "set or replace an item's mask (a matte asset's luma; keyframes on its params stay)",
        || schema_of::<mask::SetArgs>("mask.set"),
    ),
    edit::<s::MaskRemove>(
        "mask.remove",
        "mask",
        "<i>",
        "remove an item's mask, with the keyframes of its params",
        || schema_of::<mask::RemoveArgs>("mask.remove"),
    ),
    edit::<s::CaptionImport>(
        "caption.import",
        "caption",
        "--track <t> (--words <file.json>|--srt <file>) --style <s> [--at <time>]",
        "import timed words or SRT as caption blocks in one tx; binds $cap1..; echoes SRT warnings",
        || {
            one_of(
                schema_of::<caption::ImportArgs>("caption.import"),
                "words",
                "srt",
            )
        },
    ),
    edit::<s::CaptionSetText>(
        "caption.set-text",
        "caption",
        "<capN> <text>",
        "replace a caption's text (words re-timed)",
        || schema_of::<caption::SetTextArgs>("caption.set-text"),
    ),
    edit::<s::CaptionSplit>(
        "caption.split",
        "caption",
        "<capN> --word <n>",
        "cut a caption before word n (0-based); binds $cap",
        || schema_of::<caption::SplitArgs>("caption.split"),
    ),
    edit::<s::CaptionMerge>(
        "caption.merge",
        "caption",
        "<capN> <capN>",
        "join two adjacent captions",
        || schema_of::<caption::MergeArgs>("caption.merge"),
    ),
    edit::<s::CaptionStyle>(
        "caption.style",
        "caption",
        "<capN> <style> [--set p=v]... [--clear]",
        "restyle a caption; --set replaces its overrides, --clear drops them",
        || schema_of::<caption::StyleArgs>("caption.style"),
    ),
    edit::<s::StyleAdd>(
        "style.add",
        "style",
        "--name <s> [--from <preset:x|stN|@pub/pack:name>] [--set p=v]...",
        "add a caption style (a copy of a pack's with --from @pub/pack:name); binds $style",
        || schema_of::<style::AddArgs>("style.add"),
    ),
    edit::<s::StyleSet>(
        "style.set",
        "style",
        "<stN> <path> (<value>|--reset)",
        "set a style path (fin schema param --scope style)",
        || one_of(schema_of::<track::SetArgs>("style.set"), "value", "reset"),
    ),
    edit::<s::StyleRemove>(
        "style.remove",
        "style",
        "<stN>",
        "remove an unused style",
        || schema_of::<style::RemoveArgs>("style.remove"),
    ),
    Command {
        output: read_output_of::<s::StyleLsOutput>(),
        ..cmd(
            "style.ls",
            "style",
            "",
            "presets and project styles: font key, pinned, size, users",
            false,
            || schema_of::<project::NoArgs>("style.ls"),
        )
    },
    Command {
        output: read_output_with_rev::<eval::out::EvalFrameOutput>(),
        ..cmd(
            "eval.frame",
            "eval",
            "--at <time>",
            "frame plan at a time (server only; captions measured from pinned fonts)",
            false,
            || schema_of::<eval::FrameArgs>("eval.frame"),
        )
    },
    Command {
        output: read_output_with_rev::<eval::out::EvalAudioOutput>(),
        ..cmd(
            "eval.audio",
            "eval",
            "--range <a..b>",
            "audio plan over a range (server only)",
            false,
            || schema_of::<eval::AudioArgs>("eval.audio"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::CapsOutput>(),
        ..cmd(
            "media.caps",
            "media",
            "",
            "codecs, GPU and worker versions of this machine's media worker (server only)",
            false,
            || schema_of::<project::NoArgs>("media.caps"),
        )
    },
    Command {
        output: output_of::<cache::out::CacheStatusOutput>(),
        ..cmd(
            "cache.status",
            "cache",
            "",
            "the server's media cache: size against its cap, entries, pins, by recipe (server only)",
            false,
            || schema_of::<project::NoArgs>("cache.status"),
        )
    },
    Command {
        output: output_of::<cache::out::CacheGcOutput>(),
        ..act(
            "cache.gc",
            "cache",
            "[--to <GiB>]",
            "evict unpinned media cache entries down to the cap or lower (human-only: the server refuses fin, HUMAN_ONLY exit 7)",
            || schema_of::<cache::GcArgs>("cache.gc"),
        )
    },
    Command {
        output: output_of::<server::out::ResetIdOutput>(),
        ..act(
            "server.reset-id",
            "server",
            "",
            "renew this server data's id at the next start, a new device hash in every project (offline; SERVER_RUNNING exit 5 while finisherd runs)",
            || schema_of::<project::NoArgs>("server.reset-id"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ProbeOutput>(),
        ..cmd(
            "media.probe",
            "media",
            "<asset>",
            "decode an asset's first frame: backend, class, in-band HDR (server only; commits nothing)",
            false,
            || schema_of::<crate::commands::media_probe::ProbeArgs>("media.probe"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ProxyOutput>(),
        ..cmd(
            "media.proxy",
            "media",
            "<asset> [--tier 540|1080] [--codec h264|av1] [--no-wait]",
            "make or find a video asset's proxy (server only; H.264 without a hardware encoder: CODEC_UNAVAILABLE exit 5)",
            false,
            || schema_of::<crate::commands::media_proxy::ProxyArgs>("media.proxy"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::StatusOutput>(),
        ..cmd(
            "media.status",
            "media",
            "<asset>",
            "each proxy tier of an asset: ready, making (its job), failed or none (server only)",
            false,
            || schema_of::<crate::commands::media_proxy::StatusArgs>("media.status"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ThumbsOutput>(),
        ..cmd(
            "media.thumbs",
            "media",
            "<asset> --at <t>[,<t>…] [--max-side <px>] | --strip [--tile-height <px>] [--no-wait]",
            "thumbnails at source times, or the filmstrip, of a video asset (server only)",
            false,
            || schema_of::<crate::commands::media_thumbs::ThumbsArgs>("media.thumbs"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::PcmOutput>(),
        ..cmd(
            "media.pcm",
            "media",
            "<asset> [--recipe pcm48|pcm16m] [--no-wait]",
            "make or find an asset's PCM feed: pcm48 (48 kHz, mono kept mono) or pcm16m (16 kHz mono) (server only)",
            false,
            || schema_of::<crate::commands::media_pcm::PcmArgs>("media.pcm"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::WaveOutput>(),
        ..cmd(
            "media.wave",
            "media",
            "<asset> [--no-wait]",
            "make or find an asset's waveform peaks (5 levels of min/max pairs) and print their cache key (server only)",
            false,
            || schema_of::<crate::commands::media_wave::WaveArgs>("media.wave"),
        )
    },
    Command {
        output: output_of::<fonts::out::FontsLsOutput>(),
        ..cmd(
            "fonts.ls",
            "fonts",
            "[--catalog|--cached|--pinned] [--detail]",
            "catalog entries with cached/pinned flags; --pinned: this project's pins",
            false,
            || schema_of::<fonts::LsArgs>("fonts.ls"),
        )
    },
    Command {
        output: output_of::<fonts::out::FontsFetchOutput>(),
        ..act(
            "fonts.fetch",
            "fonts",
            "<key|entry|sha256> | --pinned",
            "download now and wait (progress on stderr; FONT_FETCH_FAILED exit 5)",
            || schema_of::<fonts::FetchArgs>("fonts.fetch"),
        )
    },
    Command {
        output: output_of::<fonts::out::FontsStatusOutput>(),
        ..cmd(
            "fonts.status",
            "fonts",
            "",
            "every font file's state on this server",
            false,
            || schema_of::<project::NoArgs>("fonts.status"),
        )
    },
    edit::<fonts::out::FontsPin>(
        "fonts.pin",
        "fonts",
        "<family> [--weight <n>] [--italic] [--asset <aN>] [--fallback <n>]",
        "pin a catalog face (or a font asset's) by SHA-256",
        || schema_of::<fonts::PinArgs>("fonts.pin"),
    ),
    edit::<fonts::out::FontsRepin>(
        "fonts.repin",
        "fonts",
        "<key> [--catalog-version <v>]",
        "move a catalog pin to this server's catalog file",
        || schema_of::<fonts::RepinArgs>("fonts.repin"),
    ),
    edit::<fonts::out::FontsUnpin>(
        "fonts.unpin",
        "fonts",
        "<key>",
        "remove an unused pin (FONT_IN_USE lists users)",
        || schema_of::<fonts::UnpinArgs>("fonts.unpin"),
    ),
    Command {
        output: output_of::<diagnostics::out::DiagnosticsShowOutput>(),
        ..cmd(
            "diagnostics.show",
            "diagnostics",
            "",
            "the consent and its basis, files, sizes, counts per kind, project flags, drops",
            false,
            || schema_of::<diagnostics::ShowArgs>("diagnostics.show"),
        )
    },
    Command {
        output: lines_of::<diagnostics::out::ExportLine>(),
        ..cmd(
            "diagnostics.export",
            "diagnostics",
            "[--since <date>] [--project <id>] [--kind <k>]... [--limit <n>] [--as-upload diagnostics|training]",
            "JSONL of the recorded entries, newest last (--as-upload: what an uploader would get); an error after some lines is the last line",
            false,
            || schema_of::<diagnostics::ExportArgs>("diagnostics.export"),
        )
    },
    Command {
        output: output_of::<diagnostics::out::DiagnosticsPurgeOutput>(),
        ..act(
            "diagnostics.purge",
            "diagnostics",
            "(--all|--project <id>|--before <date>)",
            "delete recorded entries (and their blobs); --all also deletes the key",
            || schema_of::<diagnostics::PurgeArgs>("diagnostics.purge"),
        )
    },
    Command {
        output: output_of::<diagnostics::out::DiagnosticsProjectOutput>(),
        ..act(
            "diagnostics.project",
            "diagnostics",
            "never|default [--project <dir|id>]",
            "never: record nothing about the project (its entries are purged); default: follow settings",
            || schema_of::<diagnostics::ProjectArgs>("diagnostics.project"),
        )
    },
    Command {
        output: output_of::<diagnostics::out::ConsentState>(),
        ..act(
            "diagnostics.consent",
            "diagnostics",
            "<diagnostics|training> <on|off|unset> (training: off|unset only)",
            "set what is recorded; opting in to training is a person's choice, not a command's",
            || schema_of::<diagnostics::ConsentArgs>("diagnostics.consent"),
        )
    },
];
