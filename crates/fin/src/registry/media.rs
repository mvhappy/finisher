//! The `media` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `media` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::project;
use crate::registry::{Command, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 930;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<crate::commands::media_caps::out::CapsOutput>(),
        sample: "media caps",
        ..read(
            930,
            "media.caps",
            "media",
            "",
            "codecs, GPU and worker versions of this machine's media worker (server only)",
            || schema_of::<project::NoArgs>("media.caps"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ProbeOutput>(),
        sample: "media probe a1",
        ..read(
            960,
            "media.probe",
            "media",
            "<asset>",
            "decode an asset's first frame: backend, class, in-band HDR (server only; commits nothing)",
            || schema_of::<crate::commands::media_probe::ProbeArgs>("media.probe"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ProxyOutput>(),
        sample: "media proxy a1 --tier 1080 --codec av1 --no-wait",
        ..read(
            970,
            "media.proxy",
            "media",
            "<asset> [--tier 540|1080] [--codec h264|av1] [--no-wait]",
            "make or find a video asset's proxy (server only; H.264 without a hardware encoder: CODEC_UNAVAILABLE exit 5)",
            || schema_of::<crate::commands::media_proxy::ProxyArgs>("media.proxy"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::StatusOutput>(),
        sample: "media status a1",
        ..read(
            980,
            "media.status",
            "media",
            "<asset>",
            "each proxy tier of an asset: ready, making (its job), failed or none (server only)",
            || schema_of::<crate::commands::media_proxy::StatusArgs>("media.status"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::ThumbsOutput>(),
        sample: "media thumbs a1 --at 0,1.5s --max-side 128 --no-wait",
        ..read(
            990,
            "media.thumbs",
            "media",
            "<asset> --at <t>[,<t>…] [--max-side <px>] | --strip [--tile-height <px>] [--no-wait]",
            "thumbnails at source times, or the filmstrip, of a video asset (server only)",
            || schema_of::<crate::commands::media_thumbs::ThumbsArgs>("media.thumbs"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::PcmOutput>(),
        sample: "media pcm a1 --recipe pcm16m --no-wait",
        ..read(
            1000,
            "media.pcm",
            "media",
            "<asset> [--recipe pcm48|pcm16m] [--no-wait]",
            "make or find an asset's PCM feed: pcm48 (48 kHz, mono kept mono) or pcm16m (16 kHz mono) (server only)",
            || schema_of::<crate::commands::media_pcm::PcmArgs>("media.pcm"),
        )
    },
    Command {
        output: output_of::<crate::commands::media_caps::out::WaveOutput>(),
        sample: "media wave a1 --no-wait",
        ..read(
            1010,
            "media.wave",
            "media",
            "<asset> [--no-wait]",
            "make or find an asset's waveform peaks (5 levels of min/max pairs) and print their cache key (server only)",
            || schema_of::<crate::commands::media_wave::WaveArgs>("media.wave"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("media.caps", rpc!("media.capabilities"), NONE),
    row!(
        "media.probe",
        rpc!("media.probeDeep"),
        &["projectId", "branch", "asset"]
    ),
    row!(
        "media.proxy",
        rpc!("media.proxy"),
        &["projectId", "branch", "asset", "tier", "codec"]
    ),
    row!(
        "media.status",
        rpc!("media.proxy.status"),
        &["projectId", "branch", "asset"]
    ),
    row!(
        "media.thumbs",
        rpc!("media.thumbs"),
        &[
            "projectId",
            "branch",
            "asset",
            "at",
            "strip",
            "maxSide",
            "tileHeight"
        ]
    ),
    row!(
        "media.pcm",
        rpc!("media.pcm"),
        &["projectId", "branch", "asset", "recipe"]
    ),
    row!(
        "media.wave",
        rpc!("media.waveform"),
        &["projectId", "branch", "asset"]
    ),
];
