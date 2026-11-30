//! What a stream promises: the whole file's frames at any position, and every refusal `decode` makes.

use super::*;
use crate::{Keep, decode};
use mxm_audio_file::{Bits, Target, encode};
use std::io::{Cursor, Read, Seek, SeekFrom};

const LOSSLESS: [(Target, &str); 7] = [
    (Target::WavFloat32, "wav"),
    (Target::Wav(Bits::Sixteen), "wav"),
    (Target::Wav(Bits::TwentyFour), "wav"),
    (Target::Aiff(Bits::Sixteen), "aiff"),
    (Target::Aiff(Bits::TwentyFour), "aif"),
    (Target::Flac(Bits::Sixteen), "flac"),
    (Target::Flac(Bits::TwentyFour), "flac"),
];

fn roomy(keep: Keep) -> Limits {
    Limits::new(10_000_000, AtLimit::Refuse, keep)
}

fn open_bytes(bytes: Vec<u8>, extension: &str, limits: &Limits) -> Result<Stream, Error> {
    Stream::open(Box::new(Cursor::new(bytes)), Some(extension), limits)
}

/// A deterministic two-tone signal with noise, so FLAC has real work and positions differ.
fn signal(frames: usize, channels: u16) -> Vec<f32> {
    let mut state = 0x2545_F491u32;
    (0..frames * usize::from(channels))
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let noise = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let channel = i % usize::from(channels);
            let frame = (i / usize::from(channels)) as f32;
            (frame * (0.013 + 0.005 * channel as f32)).sin() * 0.6 + noise * 0.2
        })
        .collect()
}

/// The test's own position generator, xorshift32, so a failure names a reproducible draw.
struct Draws(u32);

impl Draws {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        u64::from(self.0) % n.max(1)
    }
}

fn read_all(stream: &mut Stream, chunk_frames: usize) -> Result<Vec<f32>, Error> {
    let channels = stream.info().channels;
    let mut out = Vec::new();
    let mut buffer = vec![0.0f32; chunk_frames * channels];
    loop {
        let frames = stream.read(&mut buffer)?;
        if frames == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buffer[..frames * channels]);
    }
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn streamed_frames_are_the_whole_files_frames_at_every_position() {
    // V1 of ops' plan-mxm-multisampler.md: 200 random positions per file, each read compared bit for
    // bit with `decode`'s frames at the same place, in every lossless target.
    let frames = 60_000usize;
    let channels = 2u16;
    let source = signal(frames, channels);
    for (target, extension) in LOSSLESS {
        let (bytes, _) = encode(&source, channels, 48_000, target).expect("encodes");
        let whole = decode(
            Box::new(Cursor::new(bytes.clone())),
            Some(extension),
            &roomy(Keep::AllUpTo(2)),
        )
        .expect("decodes whole");
        let mut stream =
            open_bytes(bytes, extension, &roomy(Keep::AllUpTo(2))).expect("opens as a stream");
        assert_eq!(stream.info().frames, frames as u64, "{target:?}");
        assert_eq!(stream.info().sample_rate, 48_000, "{target:?}");
        assert_eq!(
            stream.info().float,
            target == Target::WavFloat32,
            "{target:?}"
        );

        // In order, in an odd chunk size, from the start.
        assert_eq!(
            bits(&read_all(&mut stream, 777).expect("reads")),
            bits(&whole.interleaved),
            "{target:?}: the whole stream in order"
        );

        let mut draws = Draws(0x9E37_79B9);
        let mut buffer = vec![0.0f32; 5_000 * 2];
        for draw in 0..200 {
            let at = draws.below(frames as u64 + 1);
            let want = 1 + draws.below(4_999) as usize;
            stream.seek(at).expect("seeks");
            let got = stream.read(&mut buffer[..want * 2]).expect("reads");
            let expected_frames = want.min(frames - at as usize);
            assert_eq!(
                got, expected_frames,
                "{target:?} draw {draw}: frames at {at}"
            );
            let from = at as usize * 2;
            assert_eq!(
                bits(&buffer[..got * 2]),
                bits(&whole.interleaved[from..from + got * 2]),
                "{target:?} draw {draw}: {got} frames at {at}"
            );
            assert_eq!(stream.position(), at + got as u64);
        }
    }
}

#[test]
fn keep_first_streams_the_leading_channels() {
    let source = signal(4_000, 2);
    let (bytes, _) = encode(&source, 2, 44_100, Target::Flac(Bits::Sixteen)).expect("encodes");
    let whole = decode(
        Box::new(Cursor::new(bytes.clone())),
        Some("flac"),
        &roomy(Keep::First(1)),
    )
    .expect("decodes");
    let mut stream = open_bytes(bytes, "flac", &roomy(Keep::First(1))).expect("opens");
    assert_eq!(stream.info().channels, 1);
    assert_eq!(stream.info().source_channels, 2);
    stream.seek(1_234).expect("seeks");
    let mut buffer = vec![0.0f32; 100];
    assert_eq!(stream.read(&mut buffer).expect("reads"), 100);
    assert_eq!(bits(&buffer), bits(&whole.interleaved[1_234..1_334]));
}

#[test]
fn a_skipped_flac_frame_is_refused_when_the_stream_reaches_it() {
    let source = signal(40_000, 2);
    let (mut bytes, _) = encode(&source, 2, 48_000, Target::Flac(Bits::Sixteen)).expect("encodes");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x5A;
    // Read in order from the start, and read from a seek before the damage.
    for from in [None, Some(2_000u64)] {
        let mut stream =
            open_bytes(bytes.clone(), "flac", &roomy(Keep::AllUpTo(2))).expect("opens");
        if let Some(at) = from {
            stream.seek(at).expect("seeks before the damage");
        }
        match read_all(&mut stream, 1_024) {
            Err(Error::Damaged(what)) => assert!(what.contains("missing"), "{from:?}: {what}"),
            other => panic!(
                "{from:?}: a skipped frame streamed as {:?}",
                other.map(|v| v.len())
            ),
        }
        assert!(
            matches!(stream.read(&mut [0.0; 2]), Err(Error::Damaged(_))),
            "a refused stream is spent"
        );
    }
}

/// Where a FLAC file's first audio frame starts: after `fLaC` and every metadata block.
fn first_flac_frame(bytes: &[u8]) -> usize {
    assert_eq!(&bytes[..4], b"fLaC");
    let mut at = 4;
    loop {
        let last = bytes[at] & 0x80 != 0;
        let length = usize::from(bytes[at + 1]) << 16
            | usize::from(bytes[at + 2]) << 8
            | usize::from(bytes[at + 3]);
        at += 4 + length;
        if last {
            return at;
        }
    }
}

#[test]
fn a_damaged_first_flac_frame_is_refused_on_the_first_read() {
    // Pi's code review, round 1 (2026-11-29): a reader that resyncs past the first frame would hand
    // the second frame over as frame zero, and a sampler reading only a sample's head would never
    // reach the length check.
    let source = signal(40_000, 2);
    let (mut bytes, _) = encode(&source, 2, 48_000, Target::Flac(Bits::Sixteen)).expect("encodes");
    let first = first_flac_frame(&bytes);
    bytes[first + 200] ^= 0x5A;
    let mut stream = open_bytes(bytes, "flac", &roomy(Keep::AllUpTo(2))).expect("opens");
    let mut buffer = vec![0.0f32; 512 * 2];
    match stream.read(&mut buffer) {
        Err(Error::Damaged(what)) => assert!(what.contains("missing"), "{what}"),
        other => panic!("a skipped first frame read as {other:?}"),
    }
}

#[test]
fn a_non_finite_sample_past_a_stop_limit_is_not_judged() {
    // Pi's code review, round 1: what `decode` accepts under `Stop`, a stream accepts too, and a NaN
    // inside the limit still refuses both.
    let float_wav = |nan_at: usize| {
        let mut bytes = Vec::new();
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::new(Cursor::new(&mut bytes), spec).expect("writer");
        for frame in 0..64 {
            let right = if frame == nan_at { f32::NAN } else { 0.5 };
            writer.write_sample(0.5f32).expect("left");
            writer.write_sample(right).expect("right");
        }
        writer.finalize().expect("finalise");
        bytes
    };
    let stop = Limits::new(32, AtLimit::Stop, Keep::AllUpTo(2));
    let past = float_wav(40);
    assert!(decode(Box::new(Cursor::new(past.clone())), Some("wav"), &stop).is_ok());
    let mut stream = open_bytes(past, "wav", &stop).expect("opens");
    assert_eq!(
        read_all(&mut stream, 16).expect("reads to the limit").len(),
        32 * 2
    );

    let inside = float_wav(20);
    assert!(matches!(
        decode(Box::new(Cursor::new(inside.clone())), Some("wav"), &stop),
        Err(Error::NonFinite)
    ));
    let mut stream = open_bytes(inside, "wav", &stop).expect("opens");
    assert!(matches!(read_all(&mut stream, 16), Err(Error::NonFinite)));
}

#[test]
fn a_truncated_file_is_refused_never_shortened() {
    for (target, extension) in [
        (Target::Wav(Bits::Sixteen), "wav"),
        (Target::Aiff(Bits::TwentyFour), "aiff"),
        (Target::Flac(Bits::Sixteen), "flac"),
    ] {
        let (mut bytes, _) = encode(&signal(20_000, 2), 2, 48_000, target).expect("encodes");
        bytes.truncate(bytes.len() * 2 / 3);
        let result = open_bytes(bytes, extension, &roomy(Keep::AllUpTo(2)))
            .and_then(|mut stream| read_all(&mut stream, 1_000));
        assert!(
            result.is_err(),
            "{target:?}: a file cut to two thirds streamed as {:?} samples",
            result.map(|v| v.len())
        );
    }
}

#[test]
fn a_non_finite_sample_refuses_the_stream_where_it_is_read() {
    let mut bytes = Vec::new();
    {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::new(Cursor::new(&mut bytes), spec).expect("writer");
        for frame in 0..10_000 {
            let right = if frame == 7_000 { f32::NAN } else { 0.25 };
            writer.write_sample(0.25f32).expect("left");
            writer.write_sample(right).expect("right");
        }
        writer.finalize().expect("finalise");
    }
    // The NaN is in the channel the caller drops, and is refused all the same.
    let mut stream = open_bytes(bytes, "wav", &roomy(Keep::First(1))).expect("opens");
    let mut buffer = vec![0.0f32; 1_000];
    assert_eq!(stream.read(&mut buffer).expect("before the NaN"), 1_000);
    assert!(matches!(
        read_all(&mut stream, 1_000),
        Err(Error::NonFinite)
    ));
}

#[test]
fn only_wav_aiff_and_flac_stream() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    for (file, extension) in [
        ("tone.ogg", "ogg"),
        ("tone.mp3", "mp3"),
        ("tone-alac.m4a", "m4a"),
    ] {
        let bytes = std::fs::read(fixtures.join(file)).expect("fixture");
        assert!(
            matches!(
                open_bytes(bytes, extension, &roomy(Keep::AllUpTo(2))),
                Err(Error::UnsupportedCodec(_))
            ),
            "{file} must not stream"
        );
    }
}

#[test]
fn the_frame_limit_binds_the_declared_length() {
    let (bytes, _) =
        encode(&signal(9_000, 2), 2, 44_100, Target::Wav(Bits::Sixteen)).expect("encodes");
    assert!(matches!(
        open_bytes(
            bytes.clone(),
            "wav",
            &Limits::new(8_999, AtLimit::Refuse, Keep::AllUpTo(2))
        ),
        Err(Error::TooLong { max_frames: 8_999 })
    ));
    let mut stream = open_bytes(
        bytes,
        "wav",
        &Limits::new(5_000, AtLimit::Stop, Keep::AllUpTo(2)),
    )
    .expect("opens under Stop");
    assert_eq!(stream.info().frames, 5_000);
    assert_eq!(
        read_all(&mut stream, 1_024).expect("reads").len(),
        5_000 * 2
    );
}

#[test]
fn the_end_reads_nothing_and_past_it_is_the_callers_mistake() {
    let (bytes, _) =
        encode(&signal(3_000, 2), 2, 44_100, Target::Flac(Bits::Sixteen)).expect("encodes");
    let mut stream = open_bytes(bytes, "flac", &roomy(Keep::AllUpTo(2))).expect("opens");
    stream.seek(3_000).expect("the end is a position");
    assert_eq!(stream.read(&mut [0.0; 8]).expect("reads"), 0);
    assert!(matches!(stream.seek(3_001), Err(Error::Io(_))));
    assert!(
        matches!(stream.read(&mut [0.0; 3]), Err(Error::Io(_))),
        "not whole frames"
    );
    // Neither mistake spent the stream.
    stream.seek(10).expect("seeks again");
    assert_eq!(stream.read(&mut [0.0; 8]).expect("reads"), 4);
}

/// A source that panics once a read goes past `after` bytes: a stand-in for a dependency's panic.
struct PanicsPast {
    inner: Cursor<Vec<u8>>,
    after: u64,
}

impl Read for PanicsPast {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        assert!(self.inner.position() <= self.after, "a planted panic");
        self.inner.read(buf)
    }
}

impl Seek for PanicsPast {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(to)
    }
}

impl symphonia::core::io::MediaSource for PanicsPast {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.inner.get_ref().len() as u64)
    }
}

#[test]
fn a_panic_while_reading_is_contained_and_spends_the_stream() {
    let (bytes, _) =
        encode(&signal(200_000, 2), 2, 48_000, Target::Wav(Bits::Sixteen)).expect("encodes");
    let after = (bytes.len() / 2) as u64;
    let source = PanicsPast {
        inner: Cursor::new(bytes),
        after,
    };
    let mut stream =
        Stream::open(Box::new(source), Some("wav"), &roomy(Keep::AllUpTo(2))).expect("opens");
    assert!(matches!(read_all(&mut stream, 4_096), Err(Error::Panicked)));
    assert!(
        stream.read(&mut [0.0; 2]).is_err(),
        "a panicked stream is spent"
    );
}

#[test]
fn a_stream_moves_to_a_reader_thread() {
    fn moves<T: Send + 'static>() {}
    moves::<Stream>();
}
