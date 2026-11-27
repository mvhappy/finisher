//! The one checked reader of a PCM cache entry (`pcm48`, `pcm16m`; plan 8C Task 16 design
//! decision 1): `meta.json` must recompute the key asked for and describe a PCM entry of this
//! build ([`PcmEntry::of`]); each chunk is read through the caller's [`EntryFiles`] (capped at
//! its listed size), checked against its listed size and BLAKE3 before a sample of it is used,
//! and decoded as `f32` little-endian. fin-workers' `CachedSource` (the mixer's reader) and
//! fin-node's `copyPcmRange` (the `media.pcm` host call) both read through it.
//!
//! fin-media does no I/O: the caller opens the files (`fin_shm::read_checked`, no link at any
//! segment, a regular file with one link), so this module stays pure.

use fin_core::CoreError;
use serde_json::json;

use super::pcm::PcmEntry;
use crate::cache::{CacheKey, EntryMeta, MAX_META_BYTES, META_FILE};

/// How an entry's files are read: `name` (`meta.json` or a chunk the meta lists) whole, at
/// most `cap` bytes (a longer file is an error).
pub trait EntryFiles {
    fn read(&mut self, name: &str, cap: u64) -> Result<Vec<u8>, CoreError>;
}

impl<F: FnMut(&str, u64) -> Result<Vec<u8>, CoreError>> EntryFiles for F {
    fn read(&mut self, name: &str, cap: u64) -> Result<Vec<u8>, CoreError> {
        self(name, cap)
    }
}

/// `PLAN_MISMATCH {reason: cacheEntry, file?}` for an entry that is not what it says.
pub fn bad_pcm_entry(message: impl Into<String>, file: Option<&str>) -> CoreError {
    let mut details = json!({ "reason": "cacheEntry" });
    if let Some(f) = file {
        details["file"] = json!(f);
    }
    CoreError::new("PLAN_MISMATCH", message).with_details(details)
}

/// A PCM entry read chunk by chunk (module docs). One chunk is held decoded at a time.
pub struct PcmReader<F> {
    files: F,
    meta: EntryMeta,
    entry: PcmEntry,
    /// The chunk held decoded, as `(index, interleaved samples)`.
    chunk: Option<(usize, Vec<f32>)>,
}

impl<F: EntryFiles> PcmReader<F> {
    /// The entry whose key is `key`, its `meta.json` checked (module docs).
    pub fn open(mut files: F, key: &str) -> Result<PcmReader<F>, CoreError> {
        let bytes = files.read(META_FILE, MAX_META_BYTES)?;
        let meta: EntryMeta = serde_json::from_slice(&bytes)
            .map_err(|e| bad_pcm_entry(format!("meta.json: {e}"), Some(META_FILE)))?;
        let checked = meta.check()?;
        if CacheKey::parse(key)? != checked {
            return Err(bad_pcm_entry("the entry is not the one asked for", None));
        }
        let entry = PcmEntry::of(&meta)?;
        Ok(PcmReader {
            files,
            meta,
            entry,
            chunk: None,
        })
    }

    pub fn entry(&self) -> &PcmEntry {
        &self.entry
    }

    /// The entry's `meta.json` as checked by [`PcmReader::open`].
    pub fn meta(&self) -> &EntryMeta {
        &self.meta
    }

    /// Chunk `i`'s interleaved samples, read and verified on first use.
    pub fn chunk(&mut self, i: usize) -> Result<&[f32], CoreError> {
        if self.chunk.as_ref().is_none_or(|(k, _)| *k != i) {
            let f = self
                .meta
                .files
                .get(i)
                .ok_or_else(|| bad_pcm_entry("a chunk past the entry's end", None))?;
            let bytes = self.files.read(&f.name, f.bytes)?;
            if bytes.len() as u64 != f.bytes
                || blake3::hash(&bytes).to_hex().as_str() != f.blake3.as_str()
            {
                return Err(bad_pcm_entry(
                    "a chunk is not its listed size and digest",
                    Some(&f.name),
                ));
            }
            let samples = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            self.chunk = Some((i, samples));
        }
        Ok(self
            .chunk
            .as_ref()
            .map(|(_, s)| s.as_slice())
            .unwrap_or(&[]))
    }

    /// Frames `[from, from + frames)` clipped to the entry, interleaved, handed to `sink` in
    /// order one chunk's part at a time; answers how many frames were handed over.
    pub fn read_range(
        &mut self,
        from: u64,
        frames: u64,
        mut sink: impl FnMut(&[f32]) -> Result<(), CoreError>,
    ) -> Result<u64, CoreError> {
        let ch = self.entry.layout.channels();
        let per = self.entry.layout.chunk_frames();
        let end = from.saturating_add(frames).min(self.entry.frames);
        let mut k = from;
        while k < end {
            let i = (k / per) as usize;
            let in_chunk = k - i as u64 * per;
            let take = (end - k).min(per - in_chunk);
            let samples = self.chunk(i)?;
            let s = in_chunk as usize * ch;
            sink(&samples[s..s + take as usize * ch])?;
            k += take;
        }
        Ok(end.saturating_sub(from))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::backend::VendorClass;
    use crate::cache::EntryFile;
    use crate::jobs::{PcmLayout, PcmRecipe, chunk_name, pcm_key_input};

    /// An entry of `samples` (mono `pcm16m`) as its files, with `per` frames to a chunk (the
    /// last shorter) listed as the real chunk size so `PcmEntry::of` accepts them.
    fn entry(samples: &[f32]) -> (String, BTreeMap<String, Vec<u8>>) {
        let input = pcm_key_input(
            "fp",
            PcmRecipe::Pcm16m,
            PcmLayout::Mono,
            VendorClass::Software,
        );
        let per = PcmLayout::Mono.chunk_frames() as usize;
        let mut files = BTreeMap::new();
        let mut listed = Vec::new();
        for (i, part) in samples.chunks(per).enumerate() {
            let bytes: Vec<u8> = part.iter().flat_map(|s| s.to_le_bytes()).collect();
            listed.push(EntryFile {
                name: chunk_name(i),
                bytes: bytes.len() as u64,
                blake3: blake3::hash(&bytes).to_hex().to_string(),
            });
            files.insert(chunk_name(i), bytes);
        }
        let meta = EntryMeta {
            key: CacheKey::compute(&input).to_string(),
            fingerprint: input.fingerprint.clone(),
            recipe: input.recipe.clone(),
            recipe_version: input.recipe_version,
            params: input.params.clone(),
            render_version: input.render_version,
            decoder_class: input.decoder_class,
            encoder: None,
            files: listed,
            media: None,
            tone_mapped: None,
            created_at: 1,
        };
        files.insert(META_FILE.into(), serde_json::to_vec(&meta).unwrap());
        (meta.key, files)
    }

    fn files_of(
        files: BTreeMap<String, Vec<u8>>,
    ) -> impl FnMut(&str, u64) -> Result<Vec<u8>, CoreError> {
        move |name, cap| {
            let b = files
                .get(name)
                .cloned()
                .ok_or_else(|| CoreError::new("IO_ERROR", name))?;
            if b.len() as u64 > cap {
                return Err(CoreError::new("SHM_REFUSED", "overCap"));
            }
            Ok(b)
        }
    }

    #[test]
    fn reads_a_range_across_chunks_exactly() {
        let per = PcmLayout::Mono.chunk_frames() as usize;
        let samples: Vec<f32> = (0..per * 2 + 1000).map(|i| i as f32).collect();
        let (key, files) = entry(&samples);
        let mut r = PcmReader::open(files_of(files), &key).unwrap();
        assert_eq!(r.entry().frames, samples.len() as u64);
        let mut got = Vec::new();
        let n = r
            .read_range(per as u64 - 5, per as u64 + 10, |s| {
                got.extend_from_slice(s);
                Ok(())
            })
            .unwrap();
        assert_eq!(n, per as u64 + 10);
        assert_eq!(got, samples[per - 5..2 * per + 5]);
        // Clipped at the end.
        let mut tail = Vec::new();
        let n = r
            .read_range(samples.len() as u64 - 3, 100, |s| {
                tail.extend_from_slice(s);
                Ok(())
            })
            .unwrap();
        assert_eq!((n, tail.as_slice()), (3, &samples[samples.len() - 3..]));
    }

    #[test]
    fn refuses_another_key_and_a_bad_chunk() {
        let (key, mut files) = entry(&[0.5; 64]);
        let other = CacheKey::compute(&pcm_key_input(
            "fp2",
            PcmRecipe::Pcm16m,
            PcmLayout::Mono,
            VendorClass::Software,
        ));
        let e = PcmReader::open(files_of(files.clone()), other.as_str())
            .err()
            .unwrap();
        assert_eq!(e.code, "PLAN_MISMATCH");
        files.get_mut(&chunk_name(0)).unwrap()[0] ^= 1;
        let mut r = PcmReader::open(files_of(files), &key).unwrap();
        let e = r.read_range(0, 1, |_| Ok(())).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["file"]),
            ("PLAN_MISMATCH", &json!(chunk_name(0)))
        );
    }
}
