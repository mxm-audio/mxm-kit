//! A lossless file read in pieces: opened once, positioned at any frame, read on block by block.
//!
//! **For a sampler that streams from disk** (mxm-multisampler's reader threads, its plan's P2):
//! hundreds of voices each read a few thousand frames at a time from the middle of a file, so a
//! whole-file [`decode`](crate::decode) is the wrong shape. **WAV, AIFF and FLAC only**: the
//! lossless containers whose length is declared exactly and whose readers seek to the frame. Every
//! other codec is refused here and stays [`decode`](crate::decode)'s.
//!
//! **It refuses what [`decode`](crate::decode) refuses**, through the same opening half
//! (`open_track`): not audio, an unsupported codec, too many channels, a packet over budget, and
//! while reading, audio a reader skipped (packet timestamps must be continuous, across a seek too),
//! a non-finite sample in any source channel, and a file that ends short of the length it declares.
//! A panic inside symphonia becomes [`Error::Panicked`]. **After any refusal the stream is spent**:
//! every later call refuses, and the caller opens the file again.
//!
//! **Bit-identical to the whole file.** The frames read after a seek are the frames
//! [`decode`](crate::decode) returns at the same positions, sample for sample: symphonia's WAV and
//! FLAC readers seek to the packet boundary at or before the frame asked for, and the frames up to
//! it are decoded and discarded.
//!
//! **Memory**: one decoded packet (at most the track's declared packet size × its channels), grown
//! fallibly. Off the audio thread, always: opening, seeking and reading all allocate or read.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoder;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo};
use symphonia::core::units::Timestamp;

use crate::{
    AtLimit, Codec, Container, Error, Limits, NOTICE, Opened, check_channels, damaged, is_float,
    open_track,
};

/// What a stream's file declared about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamInfo {
    /// Channels each read frame holds, as the caller's [`Keep`](crate::Keep) chose them.
    pub channels: usize,
    /// Channels the file holds.
    pub source_channels: usize,
    pub sample_rate: u32,
    /// Bits per decoded sample, where the codec states it.
    pub bits_per_sample: Option<u32>,
    /// The file stores floating-point samples.
    pub float: bool,
    pub codec: Codec,
    pub container: Container,
    /// Frames the stream holds: the declared length, or the caller's limit under
    /// [`AtLimit::Stop`] where the file is longer.
    pub frames: u64,
}

/// A WAV, AIFF or FLAC file opened for reading in pieces. See the module's notes.
pub struct Stream {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    info: StreamInfo,
    /// The frame the next read returns.
    position: u64,
    /// The last decoded packet, interleaved over every source channel.
    pending: Vec<f32>,
    /// Frames in `pending`, and how many of them were already read or discarded.
    pending_frames: usize,
    pending_read: usize,
    /// Frames still to discard after a seek, from the packet boundary the reader landed on.
    skip: u64,
    /// Where the next packet should start: by its duration, and counting its trims as well.
    expected_start: Option<(i64, i64)>,
    /// A refusal or a panic spent the stream.
    spent: bool,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream")
            .field("info", &self.info)
            .field("position", &self.position)
            .field("spent", &self.spent)
            .finish_non_exhaustive()
    }
}

impl Stream {
    /// Open the file at `path` within `limits`. `limits.max_frames` bounds the file's declared
    /// length: [`AtLimit::Refuse`] refuses a longer file, [`AtLimit::Stop`] streams its first
    /// `max_frames`.
    pub fn open_file(path: impl AsRef<Path>, limits: &Limits) -> Result<Stream, Error> {
        let path = path.as_ref();
        let file = std::fs::File::open(path).map_err(Error::Io)?;
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_owned);
        Stream::open(Box::new(file), extension.as_deref(), limits)
    }

    /// Open any seekable source — a file, or bytes in a `Cursor`.
    pub fn open(
        source: Box<dyn symphonia::core::io::MediaSource>,
        extension_hint: Option<&str>,
        limits: &Limits,
    ) -> Result<Stream, Error> {
        // The notice stays in every binary that can decode, as `decode` keeps it.
        std::hint::black_box(NOTICE);
        catch_unwind(AssertUnwindSafe(|| {
            open_inner(source, extension_hint, limits)
        }))
        .unwrap_or(Err(Error::Panicked))
    }

    /// What the file declared.
    pub fn info(&self) -> &StreamInfo {
        &self.info
    }

    /// The frame the next [`read`](Stream::read) returns.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Position the stream at `frame`, `0..=info().frames`; at `frames` a read returns nothing. A
    /// frame past the end is the caller's mistake: refused as invalid input, and the stream stays
    /// usable.
    pub fn seek(&mut self, frame: u64) -> Result<(), Error> {
        if frame > self.info.frames {
            return Err(invalid_input(format!(
                "frame {frame} is past the stream's {} frames",
                self.info.frames
            )));
        }
        self.guarded(|stream| stream.seek_inner(frame))
    }

    /// Read frames into `out`, interleaved over the kept channels, from the current position on.
    /// Returns the frames written: fewer than asked only at the end, and 0 there. `out` must hold
    /// a whole number of frames; one that does not is refused as invalid input, and the stream stays
    /// usable.
    pub fn read(&mut self, out: &mut [f32]) -> Result<usize, Error> {
        if !out.len().is_multiple_of(self.info.channels) {
            return Err(invalid_input(format!(
                "{} samples are not a whole number of {}-channel frames",
                out.len(),
                self.info.channels
            )));
        }
        self.guarded(|stream| stream.read_inner(out))
    }

    /// **A refusal or a panic spends the stream.** symphonia's reader and decoder are in an unknown
    /// state after either, so every later call refuses rather than reading on from it.
    fn guarded<T>(
        &mut self,
        body: impl FnOnce(&mut Stream) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.spent {
            return Err(Error::Damaged(
                "the stream was refused earlier; open the file again".to_owned(),
            ));
        }
        let result = catch_unwind(AssertUnwindSafe(|| body(self))).unwrap_or(Err(Error::Panicked));
        if result.is_err() {
            self.spent = true;
        }
        result
    }

    fn seek_inner(&mut self, frame: u64) -> Result<(), Error> {
        self.pending_frames = 0;
        self.pending_read = 0;
        self.skip = 0;
        self.position = frame;
        if frame == self.info.frames {
            // Nothing is left to read; a later seek positions the reader again.
            return Ok(());
        }
        let ts =
            i64::try_from(frame).map_err(|_| invalid_input("frame out of range".to_owned()))?;
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Timestamp {
                    ts: Timestamp::new(ts),
                    track_id: self.track_id,
                },
            )
            .map_err(damaged)?;
        self.decoder.reset();
        let actual = seeked.actual_ts.get();
        let required = seeked.required_ts.get();
        if actual < 0 || actual > required || required != ts {
            return Err(Error::Damaged(format!(
                "the reader seeked to {actual} for frame {ts}"
            )));
        }
        self.skip = (required - actual) as u64;
        // The first packet after the seek must start where the reader landed.
        self.expected_start = Some((actual, actual));
        Ok(())
    }

    fn read_inner(&mut self, out: &mut [f32]) -> Result<usize, Error> {
        let channels = self.info.channels;
        let source_channels = self.info.source_channels;
        let wanted = out.len() / channels;
        let mut written = 0usize;
        while written < wanted && self.position < self.info.frames {
            if self.pending_read == self.pending_frames {
                if !self.fill()? {
                    // **Short of the declared length is truncation**, as `decode` holds it.
                    return Err(Error::Damaged(format!(
                        "truncated: the audio ends at frame {} of {}",
                        self.position, self.info.frames
                    )));
                }
                continue;
            }
            let until_end = usize::try_from(self.info.frames - self.position).unwrap_or(usize::MAX);
            let take = (self.pending_frames - self.pending_read)
                .min(wanted - written)
                .min(until_end);
            let from = &self.pending[self.pending_read * source_channels..];
            let to = &mut out[written * channels..(written + take) * channels];
            for (frame, target) in from
                .chunks_exact(source_channels)
                .zip(to.chunks_exact_mut(channels))
            {
                target.copy_from_slice(&frame[..channels]);
            }
            self.pending_read += take;
            self.position += take as u64;
            written += take;
        }
        Ok(written)
    }

    /// Decode the next packet into `pending`, discarding what a seek left to skip. Returns whether
    /// a frame is there to read; `false` is the end of the file.
    fn fill(&mut self) -> Result<bool, Error> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(error) => return Err(damaged(error)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            // **Skipped audio is damage**, exactly as `decode` finds it: symphonia's FLAC reader
            // resyncs past a frame whose checksum fails and says nothing.
            let start = packet.pts.get();
            if let Some((by_duration, with_trims)) = self.expected_start {
                if start != by_duration && start != with_trims {
                    return Err(Error::Damaged(format!(
                        "audio is missing: the stream jumps from {by_duration} to {start}"
                    )));
                }
            }
            let end = start.checked_add_unsigned(packet.dur.get());
            let trims = packet.trim_start.get().checked_add(packet.trim_end.get());
            self.expected_start = match (end, trims) {
                (Some(end), Some(trims)) => end.checked_add_unsigned(trims).map(|with| (end, with)),
                _ => None,
            };
            if self.expected_start.is_none() {
                return Err(Error::Damaged(
                    "a packet timestamp is out of range".to_owned(),
                ));
            }
            let buffer = self.decoder.decode(&packet).map_err(damaged)?;
            let frames = buffer.frames();
            if frames == 0 {
                continue;
            }
            if buffer.spec().channels().count() != self.info.source_channels {
                return Err(Error::Damaged("the channel layout changed".to_owned()));
            }
            let values = buffer.samples_interleaved();
            if values > self.pending.capacity() {
                self.pending
                    .try_reserve_exact(values - self.pending.len())
                    .map_err(|_| Error::OutOfMemory)?;
            }
            self.pending.clear();
            self.pending.resize(values, 0.0);
            buffer.copy_to_slice_interleaved(&mut self.pending[..]);
            // **Every source channel of every frame in the stream's range is checked**, kept or not,
            // as `decode` checks them; frames past the range (a `Stop` limit's) are never read, and
            // are not judged, as `decode` does not judge them.
            let in_range = usize::try_from(
                (i128::from(self.info.frames) - i128::from(start)).clamp(0, frames as i128),
            )
            .unwrap_or(frames);
            if self.pending[..in_range * self.info.source_channels]
                .iter()
                .any(|sample| !sample.is_finite())
            {
                return Err(Error::NonFinite);
            }
            let skipped = usize::try_from(self.skip).unwrap_or(usize::MAX).min(frames);
            self.skip -= skipped as u64;
            if skipped == frames {
                continue;
            }
            self.pending_frames = frames;
            self.pending_read = skipped;
            return Ok(true);
        }
    }
}

fn open_inner(
    source: Box<dyn symphonia::core::io::MediaSource>,
    extension_hint: Option<&str>,
    limits: &Limits,
) -> Result<Stream, Error> {
    let Opened {
        format,
        decoder,
        track_id,
        params,
        codec,
        container,
        sample_rate,
        declared_end,
        start_ts,
        ..
    } = open_track(source, extension_hint, limits)?;
    let lossless_container = matches!(
        container,
        Container::Wav | Container::Aiff | Container::Flac
    );
    if !lossless_container || !matches!(codec, Codec::Pcm | Codec::Flac) {
        return Err(Error::UnsupportedCodec(format!(
            "streamed reading takes WAV, AIFF and FLAC, not {codec:?} in {container:?}"
        )));
    }
    // **A streamed file declares its length and starts at frame zero**: a voice's loop points and
    // release are frame positions in it, and truncation is judged against the declaration.
    let declared = match declared_end {
        Some(frames) if frames > 0 && start_ts == 0 => frames,
        Some(0) => return Err(Error::Empty),
        _ => {
            return Err(Error::UnsupportedCodec(
                "a stream that does not declare its length from frame zero".to_owned(),
            ));
        }
    };
    let source_channels = params
        .channels
        .as_ref()
        .map(|c| c.count())
        .ok_or_else(|| Error::Damaged("no channel count".to_owned()))?;
    let channels = check_channels(source_channels, limits)?;
    let max_frames = limits.max_frames as u64;
    let frames = if declared > max_frames {
        match limits.at_limit {
            AtLimit::Refuse => {
                return Err(Error::TooLong {
                    max_frames: limits.max_frames,
                });
            }
            AtLimit::Stop => max_frames,
        }
    } else {
        declared
    };
    if frames == 0 {
        return Err(Error::Empty);
    }
    let mut pending = Vec::new();
    if let Some(packet) = params.max_frames_per_packet {
        let values = usize::try_from(packet)
            .ok()
            .and_then(|frames| frames.checked_mul(source_channels))
            .ok_or(Error::OutOfMemory)?;
        pending
            .try_reserve_exact(values)
            .map_err(|_| Error::OutOfMemory)?;
    }
    Ok(Stream {
        format,
        decoder,
        track_id,
        info: StreamInfo {
            channels,
            source_channels,
            sample_rate,
            bits_per_sample: params.bits_per_sample,
            float: is_float(&params),
            codec,
            container,
            frames,
        },
        position: 0,
        pending,
        pending_frames: 0,
        pending_read: 0,
        skip: 0,
        // **The first packet must start at frame zero**, which a streamed file declares it does: a
        // reader that skipped a damaged first frame would otherwise hand later audio over as frame 0,
        // and a sampler reading only a sample's head would never reach the length check.
        expected_start: Some((0, 0)),
        spent: false,
    })
}

fn invalid_input(what: String) -> Error {
    Error::Io(io::Error::new(io::ErrorKind::InvalidInput, what))
}

#[cfg(test)]
mod tests;
