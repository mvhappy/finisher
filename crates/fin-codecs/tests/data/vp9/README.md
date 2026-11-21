# libvpx VP9 test vectors

Provenance: the test vectors of the libvpx project (the WebM Project), **v1.17.0**
(`https://github.com/webmproject/libvpx`, tag `v1.17.0`), downloaded from the WebM project's
test-data storage (`https://storage.googleapis.com/downloads.webmproject.org/test_data/libvpx/<file>`).
Each file is the one `test/test-data.sha1` of that tag names: `SHA1SUMS` holds the matching lines
(`<sha1> *<file>`) and `tests/vp9_vectors.rs` (`vectors_match_libvpx_sha1`) checks every file against
it. Nothing here is edited.

Licence: **BSD-3-Clause**, with libvpx (its `LICENSE` and the `PATENTS` grant at the tag). The
test vectors are distributed with libvpx under the same terms.

Each `<name>.webm` has its `<name>.webm.md5`: one MD5 per decoded frame (`<md5>  <name>-<w>x<h>-<n>.i420`; `.i444` for the 4:4:4 vector),
the output of libvpx's own decoder. They are the VP9 T3 reference where libvpx is not built
(Windows, plan 6B-2 OD11).

| Vector | Covers |
|---|---|
| `vp90-2-02-size-08x08`, `-10x10`, `-66x66`, `-130x132`, `vp90-2-11-size-351x287` | tiny, non-multiple-of-8 and odd sizes |
| `vp90-2-10-show-existing-frame`, `-frame2`, `vp90-2-17-show-existing-frame` | `show_existing_frame` |
| `vp90-2-16-intra-only` | intra-only frames, reset and refresh rules |
| `vp90-2-21-resize_inter_320x180_5_1-2`, `_7_3-4` | resizing with reference scaling |
| `vp90-2-20-big_superframe-01`, `-02` | superframes, hidden frames |
| `vp90-2-03-deltaq` | delta-q (quantiser deltas) |
| `vp92-2-20-10bit-yuv420` | profile 2, 10-bit 4:2:0 |
| `vp91-2-04-yuv444` | profile 1, 4:4:4 (the decoders refuse it: `CODEC_UNAVAILABLE`) |

Total size: under 1 MiB (budget 2 MiB, checked by the test). Real footage stays in
`FIN_MEDIA_FIXTURES`.

`MANIFEST.json` lists every `.webm` here with its source URL, licence (`BSD-3-Clause`, licensor
libvpx (WebM project)), SHA-256 and byte size. This is the one folder where media may be committed
(owner decision 2026-11-19): `scripts/check-eval-fixtures.mjs` (in `pnpm gates`) refuses a media
file without a matching entry, one over **256 KiB**, and the folder over **2 MiB** in total. Adding
a vector means adding its line to `SHA1SUMS` and its entry to `MANIFEST.json`.
