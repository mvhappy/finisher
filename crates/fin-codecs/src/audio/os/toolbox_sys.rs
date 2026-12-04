//! AudioToolbox's AudioConverter and AudioFormat calls (macOS, 6C plan Task 15), each behind a
//! safe function: with [`Converter`]'s `Send` impl, the only `unsafe` code of the
//! AudioToolbox backend (6C Global Constraints). Errors are the OS's `OSStatus` numbers, never
//! its strings.
//!
//! A [`Converter`] pulls its input through [`feed`], the input callback, from an [`Input`] the
//! caller owns: one compressed packet a call for a decoder, interleaved `f32` frames for an
//! encoder. Whatever was handed out stays alive in [`Input::handed`] until the next call (the
//! converter may read it until then). With nothing pending the callback answers [`NO_INPUT`],
//! so a fill returns what it has made and the caller sends more; after [`Input::end`] it
//! answers zero packets, which ends the stream.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_audio_toolbox::{
    AudioConverterDispose, AudioConverterFillComplexBuffer, AudioConverterGetProperty,
    AudioConverterGetPropertyInfo, AudioConverterNew, AudioConverterPropertyID, AudioConverterRef,
    AudioConverterReset, AudioConverterSetProperty, AudioFormatGetProperty,
    AudioFormatGetPropertyInfo, AudioFormatInfo, kAudioFormatProperty_FirstPlayableFormatFromList,
    kAudioFormatProperty_FormatList,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioFormatListItem, AudioStreamBasicDescription,
    AudioStreamPacketDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked,
    kAudioFormatLinearPCM, kAudioFormatMPEG4AAC,
};

/// An `OSStatus` (`noErr` is 0).
pub(crate) type Status = i32;

/// The input callback's "nothing pending now" answer: a status of ours (`fin?`), not the OS's.
pub(crate) const NO_INPUT: Status = i32::from_be_bytes(*b"fin?");

/// Interleaved, packed native-endian `f32` at `rate` with `channels` channels.
pub(crate) fn float_pcm(rate: f64, channels: u32) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: rate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 4 * channels,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4 * channels,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    }
}

/// A compressed format: everything the codec fills in left zero.
pub(crate) fn compressed(
    format: u32,
    rate: f64,
    channels: u32,
    frames: u32,
) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: rate,
        mFormatID: format,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: frames,
        mBytesPerFrame: 0,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 0,
        mReserved: 0,
    }
}

/// What an AAC magic cookie (an MPEG-4 ES_Descriptor) decodes as: the format the OS would play
/// (`FirstPlayableFormatFromList` over `FormatList`, whose layers come highest first: HE-AAC v2,
/// HE-AAC, then AAC-LC) and its channel layout tag.
pub(crate) fn playable_format(cookie: &[u8]) -> Result<AudioFormatListItem, Status> {
    let info = AudioFormatInfo {
        mASBD: compressed(kAudioFormatMPEG4AAC, 0.0, 0, 0),
        mMagicCookie: NonNull::new(cookie.as_ptr() as *mut c_void).ok_or(-50)?,
        mMagicCookieSize: u32::try_from(cookie.len()).map_err(|_| -50)?,
    };
    let spec = (&info as *const AudioFormatInfo).cast::<c_void>();
    let spec_size = size_of::<AudioFormatInfo>() as u32;
    let mut size = 0u32;
    // SAFETY: `spec` points at `info` (whose cookie outlives the call) of `spec_size` bytes;
    // `size` is valid to write.
    check(unsafe {
        AudioFormatGetPropertyInfo(
            kAudioFormatProperty_FormatList,
            spec_size,
            spec,
            NonNull::from(&mut size),
        )
    })?;
    let item = size_of::<AudioFormatListItem>();
    let n = size as usize / item;
    if n == 0 {
        return Err(-50);
    }
    let empty = AudioFormatListItem {
        mASBD: compressed(0, 0.0, 0, 0),
        mChannelLayoutTag: 0,
    };
    let mut list = vec![empty; n];
    let mut size = (n * item) as u32;
    // SAFETY: as above; `list` has room for `size` bytes of items.
    check(unsafe {
        AudioFormatGetProperty(
            kAudioFormatProperty_FormatList,
            spec_size,
            spec,
            &mut size,
            list.as_mut_ptr().cast(),
        )
    })?;
    list.truncate(size as usize / item);
    let mut index = 0u32;
    let mut isize = size_of::<u32>() as u32;
    // SAFETY: the specifier is the list just read (`size` bytes); `index` is valid to write.
    let found = unsafe {
        AudioFormatGetProperty(
            kAudioFormatProperty_FirstPlayableFormatFromList,
            size,
            list.as_ptr().cast(),
            &mut isize,
            (&mut index as *mut u32).cast(),
        )
    };
    let pick = if found == 0 { index as usize } else { 0 };
    list.get(pick).or(list.first()).copied().ok_or(-50)
}

fn check(status: Status) -> Result<(), Status> {
    if status == 0 { Ok(()) } else { Err(status) }
}

/// What the input callback hands the converter, owned by the caller (boxed, so its address is
/// stable while a fill runs).
pub(crate) struct Input {
    /// Bytes not handed out yet: one compressed packet, or whole PCM frames.
    pub(crate) pending: Vec<u8>,
    /// What the last call handed out. The AAC decoder still reads a packet after it asked again
    /// and got nothing (#823: freeing it then made the decode read freed memory, so two decodes
    /// of one file differed), so a compressed packet stays here until the next one replaces it.
    handed: Vec<u8>,
    desc: AudioStreamPacketDescription,
    /// Bytes of one PCM frame; 0 for compressed input (one packet a call).
    frame_bytes: u32,
    channels: u32,
    /// No more input: the callback answers zero packets, which ends the stream.
    pub(crate) end: bool,
}

impl Input {
    pub(crate) fn new(frame_bytes: u32, channels: u32) -> Box<Input> {
        Box::new(Input {
            pending: Vec::new(),
            handed: Vec::new(),
            desc: AudioStreamPacketDescription {
                mStartOffset: 0,
                mVariableFramesInPacket: 0,
                mDataByteSize: 0,
            },
            frame_bytes,
            channels,
            end: false,
        })
    }

    pub(crate) fn clear(&mut self) {
        self.pending.clear();
        self.handed.clear();
        self.end = false;
    }

    /// The next piece for the converter, at most `want` packets: (packets, bytes).
    fn next(&mut self, want: u32) -> (u32, u32) {
        if self.frame_bytes == 0 {
            // Nothing new: the converter keeps the last packet (see `handed`).
            if self.pending.is_empty() {
                return (0, 0);
            }
            self.handed = std::mem::take(&mut self.pending);
            let n = u32::try_from(self.handed.len()).unwrap_or(u32::MAX);
            self.desc.mDataByteSize = n;
            return (u32::from(n > 0), n);
        }
        let have = self.pending.len() / self.frame_bytes as usize;
        let frames = have.min(want.max(1) as usize);
        let bytes = frames * self.frame_bytes as usize;
        self.handed.clear();
        self.handed.extend(self.pending.drain(..bytes));
        (frames as u32, bytes as u32)
    }
}

/// The converter's input callback: `user` is the [`Input`] of the fill that runs it.
unsafe extern "C-unwind" fn feed(
    _converter: AudioConverterRef,
    packets: NonNull<u32>,
    data: NonNull<AudioBufferList>,
    descs: *mut *mut AudioStreamPacketDescription,
    user: *mut c_void,
) -> Status {
    // SAFETY: `fill` passes its `&mut Input` as `user` and nothing else touches it while the
    // converter runs; `packets`, `data` and (when not null) `descs` are the converter's, valid
    // for this call; `data` has at least one buffer (interleaved input).
    unsafe {
        let input = &mut *user.cast::<Input>();
        let (n, bytes) = input.next(*packets.as_ptr());
        let list = &mut *data.as_ptr();
        list.mNumberBuffers = 1;
        list.mBuffers[0] = AudioBuffer {
            mNumberChannels: input.channels,
            mDataByteSize: bytes,
            mData: if n > 0 {
                input.handed.as_mut_ptr().cast()
            } else {
                ptr::null_mut()
            },
        };
        *packets.as_ptr() = n;
        if !descs.is_null() {
            *descs = if n > 0 && input.frame_bytes == 0 {
                &mut input.desc
            } else {
                ptr::null_mut()
            };
        }
        if n == 0 && !input.end { NO_INPUT } else { 0 }
    }
}

/// An AudioConverter; disposed of on drop.
pub(crate) struct Converter(AudioConverterRef);

// SAFETY: an AudioConverter has no thread affinity; it is used from one thread at a time
// (`&mut self` on a fill, and its owner is not `Sync`).
unsafe impl Send for Converter {}

impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: the converter is live and disposed of once, here.
        unsafe { AudioConverterDispose(self.0) };
    }
}

impl Converter {
    pub(crate) fn new(
        from: &AudioStreamBasicDescription,
        to: &AudioStreamBasicDescription,
    ) -> Result<Converter, Status> {
        let mut c: AudioConverterRef = ptr::null_mut();
        // SAFETY: both descriptions and `c` are valid for the call; `c` is written on success.
        check(unsafe {
            AudioConverterNew(
                NonNull::from(from),
                NonNull::from(to),
                NonNull::from(&mut c),
            )
        })?;
        if c.is_null() {
            return Err(-50);
        }
        Ok(Converter(c))
    }

    pub(crate) fn set(&self, id: AudioConverterPropertyID, bytes: &[u8]) -> Result<(), Status> {
        let at = NonNull::new(bytes.as_ptr() as *mut c_void).ok_or(-50)?;
        let n = u32::try_from(bytes.len()).map_err(|_| -50)?;
        // SAFETY: the converter is live; `at` points at `n` readable bytes for the call.
        check(unsafe { AudioConverterSetProperty(self.0, id, n, at) })
    }

    pub(crate) fn set_u32(&self, id: AudioConverterPropertyID, v: u32) -> Result<(), Status> {
        self.set(id, &v.to_ne_bytes())
    }

    /// A property of at most `N` bytes (zero-filled past what the converter writes).
    pub(crate) fn get<const N: usize>(
        &self,
        id: AudioConverterPropertyID,
    ) -> Result<[u8; N], Status> {
        let mut out = [0u8; N];
        let mut n = N as u32;
        // SAFETY: the converter is live; `out` has `n` writable bytes and `n` is valid to
        // write.
        check(unsafe {
            AudioConverterGetProperty(
                self.0,
                id,
                NonNull::from(&mut n),
                NonNull::from(&mut out).cast(),
            )
        })?;
        Ok(out)
    }

    pub(crate) fn get_u32(&self, id: AudioConverterPropertyID) -> Result<u32, Status> {
        self.get::<4>(id).map(u32::from_ne_bytes)
    }

    /// A variable-size property (a magic cookie).
    pub(crate) fn get_bytes(&self, id: AudioConverterPropertyID) -> Result<Vec<u8>, Status> {
        let mut n = 0u32;
        // SAFETY: the converter is live; `n` is valid to write; the writable flag may be null.
        check(unsafe { AudioConverterGetPropertyInfo(self.0, id, &mut n, ptr::null_mut()) })?;
        let mut out = vec![0u8; n as usize];
        if out.is_empty() {
            return Ok(out);
        }
        // SAFETY: as in `get`; `out` has `n` writable bytes.
        check(unsafe {
            AudioConverterGetProperty(
                self.0,
                id,
                NonNull::from(&mut n),
                NonNull::new(out.as_mut_ptr().cast()).ok_or(-50)?,
            )
        })?;
        out.truncate(n as usize);
        Ok(out)
    }

    /// Drops every buffered packet and frame (a seek).
    pub(crate) fn reset(&self) -> Result<(), Status> {
        // SAFETY: the converter is live.
        check(unsafe { AudioConverterReset(self.0) })
    }

    /// One fill: up to `packets` output packets (frames for PCM output) into `out`, input
    /// pulled from `input`, a packet description per packet into `descs` when given (compressed
    /// output). Answers (packets, bytes, status); the status is `NO_INPUT` when `input` ran dry
    /// first, and what was made before an error still counts.
    pub(crate) fn fill(
        &mut self,
        input: &mut Input,
        out: &mut [u8],
        channels: u32,
        packets: u32,
        descs: Option<&mut [AudioStreamPacketDescription]>,
    ) -> (u32, u32, Status) {
        let packets = match &descs {
            Some(d) => packets.min(d.len() as u32),
            None => packets,
        };
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: channels,
                mDataByteSize: u32::try_from(out.len()).unwrap_or(u32::MAX),
                mData: out.as_mut_ptr().cast(),
            }],
        };
        let mut n = packets;
        let descs = descs.map_or(ptr::null_mut(), |d| d.as_mut_ptr());
        // SAFETY: the converter is live; `feed` is this module's callback and `input` is
        // exclusively its for the call; `list` describes `out`'s writable bytes; `descs` is
        // null or has room for `packets` descriptions.
        let status = unsafe {
            AudioConverterFillComplexBuffer(
                self.0,
                Some(feed),
                (input as *mut Input).cast(),
                NonNull::from(&mut n),
                NonNull::from(&mut list),
                descs,
            )
        };
        let bytes = list.mBuffers[0].mDataByteSize.min(out.len() as u32);
        (n.min(packets), bytes, status)
    }
}

#[cfg(test)]
mod tests {
    use super::Input;

    /// A call with nothing pending hands out nothing and keeps the packet handed last, at the
    /// same address (the converter may still read it); the next packet replaces it.
    #[test]
    fn an_empty_call_keeps_the_last_packet() {
        let mut input = Input::new(0, 2);
        input.pending = vec![1, 2, 3];
        assert_eq!(input.next(1), (1, 3));
        let at = input.handed.as_ptr();
        assert_eq!(input.next(1), (0, 0));
        assert_eq!(
            (input.handed.as_ptr(), input.handed.as_slice()),
            (at, &[1, 2, 3][..])
        );
        assert_eq!(input.desc.mDataByteSize, 3);
        input.pending = vec![4];
        assert_eq!(input.next(1), (1, 1));
        assert_eq!(input.handed, [4]);
    }
}
