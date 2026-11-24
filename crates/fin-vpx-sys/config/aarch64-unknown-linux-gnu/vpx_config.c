/* Copyright (c) 2011 The WebM project authors. All Rights Reserved. */
/*  */
/* Use of this source code is governed by a BSD-style license */
/* that can be found in the LICENSE file in the root of the source */
/* tree. An additional intellectual property rights grant can be found */
/* in the file PATENTS.  All contributing project authors may */
/* be found in the AUTHORS file in the root of the source tree. */
#include "vpx/vpx_codec.h"
static const char* const cfg = "--target=arm64-linux-gcc --disable-vp8 --disable-vp9-encoder --enable-vp9-decoder --enable-vp9-highbitdepth --disable-examples --disable-tools --disable-docs --disable-unit-tests --disable-postproc --disable-vp9-postproc --disable-webm-io --disable-libyuv --disable-install-bins --disable-install-docs --enable-pic --enable-multithread --size-limit=16384x16384 --enable-runtime-cpu-detect --disable-neon-dotprod --disable-neon-i8mm --disable-sve --disable-sve2";
const char *vpx_codec_build_config(void) {return cfg;}
