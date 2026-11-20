// Copyright 2022 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Finisher's trimmed copy of `cros-codecs` 0.0.6: the VP9 and AV1 bitstream parsers and the
//! bit readers they use. The decoders, backends, encoders, the H.264, HEVC and VP8 parsers and
//! the tests of the upstream crate are not part of this copy (see `UPSTREAM.md`).

// Upstream's bit reader and writer carry helpers for the H.264/HEVC parsers and the encoders
// that are not part of this copy; Finisher uses what the VP9 and AV1 parsers use.
#![allow(dead_code)]

pub mod bitstream_utils;
pub mod codec;
