//! The 4C settings, caption, style, eval and fonts commands' registry entries (plan 4C Task
//! 24), listed after the structural edits in [`crate::registry::commands`].

use crate::commands::caption::out as s;
use crate::commands::edit::out::WriteOutput;
use crate::commands::{
    cache, caption, diagnostics, effect, eval, fonts, keyframe, mask, project, style, track,
};
use crate::registry::{Command, Mark, one_of, schema_of};
use crate::registry_output::{Output, lines_of, output_of, read_output_of, read_output_with_rev};

const fn cmd(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    write: bool,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        ord,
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
        marks: &[],
        output: Output::Untyped,
    }
}

/// A composable write answering [`WriteOutput`] with `R` its `resolved` part.
const fn edit<R: serde::de::DeserializeOwned + schemars::JsonSchema>(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        output: output_of::<WriteOutput<R>>(),
        ..cmd(ord, name, group, args, summary, true, schema)
    }
}

/// A command that is no project write but changes something (`mutates`, D4).
const fn act(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        mutates: true,
        ..cmd(ord, name, group, args, summary, false, schema)
    }
}

pub const SETTINGS_COMMANDS: &[Command] = &[
    edit::<s::ParamSet>(
        740,
        "param.set",
        "param",
        "<i> <path> (<value>|--reset)",
        "set an item setting (fin schema param --scope item; effects.<fx>.<p>, slots.<id>)",
        || one_of(schema_of::<track::SetArgs>("param.set"), "value", "reset"),
    ),
    edit::<s::KeyframeSet>(
        750,
        "keyframe.set",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN> [--at <time>]) <value> [--interp hold|linear|ease|easeIn|easeOut|easeInOut|bezier:x1,y1,x2,y2]",
        "set a keyframe by time or id; --key with --at moves it (--at is item-relative; linear by default)",
        || schema_of::<keyframe::SetArgs>("keyframe.set"),
    ),
    edit::<s::KeyframeRemove>(
        760,
        "keyframe.remove",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN>)",
        "remove a keyframe by time or id",
        || schema_of::<keyframe::RemoveArgs>("keyframe.remove"),
    ),
    edit::<s::EffectAdd>(
        770,
        "effect.add",
        "effect",
        "<i> <colorAdjust|lut|blur|eq|compressor|gate|deEsser> [--index <n>] [--set p=v]...",
        "add an effect to an item; binds $fx",
        || schema_of::<effect::AddArgs>("effect.add"),
    ),
    edit::<s::EffectRemove>(
        780,
        "effect.remove",
        "effect",
        "<i> <fxN>",
        "remove an effect",
        || schema_of::<effect::RemoveArgs>("effect.remove"),
    ),
    edit::<s::EffectMove>(
        790,
        "effect.move",
        "effect",
        "<i> <fxN> --index <n>",
        "reorder an item's effects",
        || schema_of::<effect::MoveArgs>("effect.move"),
    ),
    edit::<s::MaskSet>(
        800,
        "mask.set",
        "mask",
        "<i> --matte <aN> [--feather <px>] [--choke <px>] [--invert]",
        "set or replace an item's mask (a matte asset's luma; keyframes on its params stay)",
        || schema_of::<mask::SetArgs>("mask.set"),
    ),
    edit::<s::MaskRemove>(
        810,
        "mask.remove",
        "mask",
        "<i>",
        "remove an item's mask, with the keyframes of its params",
        || schema_of::<mask::RemoveArgs>("mask.remove"),
    ),
    Command {
        marks: &[Mark::Path("words"), Mark::Path("srt")],
        ..edit::<s::CaptionImport>(
            820,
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
        )
    },
    edit::<s::CaptionSetText>(
        830,
        "caption.set-text",
        "caption",
        "<capN> <text>",
        "replace a caption's text (words re-timed)",
        || schema_of::<caption::SetTextArgs>("caption.set-text"),
    ),
    edit::<s::CaptionSplit>(
        840,
        "caption.split",
        "caption",
        "<capN> --word <n>",
        "cut a caption before word n (0-based); binds $cap",
        || schema_of::<caption::SplitArgs>("caption.split"),
    ),
    edit::<s::CaptionMerge>(
        850,
        "caption.merge",
        "caption",
        "<capN> <capN>",
        "join two adjacent captions",
        || schema_of::<caption::MergeArgs>("caption.merge"),
    ),
    edit::<s::CaptionStyle>(
        860,
        "caption.style",
        "caption",
        "<capN> <style> [--set p=v]... [--clear]",
        "restyle a caption; --set replaces its overrides, --clear drops them",
        || schema_of::<caption::StyleArgs>("caption.style"),
    ),
    edit::<s::StyleAdd>(
        870,
        "style.add",
        "style",
        "--name <s> [--from <preset:x|stN|@pub/pack:name>] [--set p=v]...",
        "add a caption style (a copy of a pack's with --from @pub/pack:name); binds $style",
        || schema_of::<style::AddArgs>("style.add"),
    ),
    edit::<s::StyleSet>(
        880,
        "style.set",
        "style",
        "<stN> <path> (<value>|--reset)",
        "set a style path (fin schema param --scope style)",
        || one_of(schema_of::<track::SetArgs>("style.set"), "value", "reset"),
    ),
    edit::<s::StyleRemove>(
        890,
        "style.remove",
        "style",
        "<stN>",
        "remove an unused style",
        || schema_of::<style::RemoveArgs>("style.remove"),
    ),
    Command {
        output: read_output_of::<s::StyleLsOutput>(),
        marks: &[Mark::Sees],
        ..cmd(
            900,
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
        marks: &[Mark::Sees],
        ..cmd(
            910,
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
        marks: &[Mark::Sees],
        ..cmd(
            920,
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
            930,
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
            940,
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
            950,
            "cache.gc",
            "cache",
            "[--to <GiB>]",
            "evict unpinned media cache entries down to the cap or lower (human-only: the server refuses fin, HUMAN_ONLY exit 7)",
            || schema_of::<cache::GcArgs>("cache.gc"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ProbeOutput>(),
        ..cmd(
            960,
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
            970,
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
            980,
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
            990,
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
            1000,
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
            1010,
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
            1020,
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
            1030,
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
            1040,
            "fonts.status",
            "fonts",
            "",
            "every font file's state on this server",
            false,
            || schema_of::<project::NoArgs>("fonts.status"),
        )
    },
    edit::<fonts::out::FontsPin>(
        1050,
        "fonts.pin",
        "fonts",
        "<family> [--weight <n>] [--italic] [--asset <aN>] [--fallback <n>]",
        "pin a catalog face (or a font asset's) by SHA-256",
        || schema_of::<fonts::PinArgs>("fonts.pin"),
    ),
    edit::<fonts::out::FontsRepin>(
        1060,
        "fonts.repin",
        "fonts",
        "<key> [--catalog-version <v>]",
        "move a catalog pin to this server's catalog file",
        || schema_of::<fonts::RepinArgs>("fonts.repin"),
    ),
    edit::<fonts::out::FontsUnpin>(
        1070,
        "fonts.unpin",
        "fonts",
        "<key>",
        "remove an unused pin (FONT_IN_USE lists users)",
        || schema_of::<fonts::UnpinArgs>("fonts.unpin"),
    ),
    Command {
        output: output_of::<diagnostics::out::DiagnosticsShowOutput>(),
        ..cmd(
            1080,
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
            1090,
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
            1100,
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
            1110,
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
            1120,
            "diagnostics.consent",
            "diagnostics",
            "<diagnostics|training> <on|off|unset> (training: off|unset only)",
            "set what is recorded; opting in to training is a person's choice, not a command's",
            || schema_of::<diagnostics::ConsentArgs>("diagnostics.consent"),
        )
    },
];
