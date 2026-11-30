//! What a [`Stream`] costs: a second of audio read in order, and a seek with its first block, for
//! 24-bit stereo FLAC and WAV at 48 kHz, in memory so the disk is not measured. mxm-multisampler's
//! plan (P2) sets its reader count from these.
//!
//! ```text
//! cargo run --release -p mxm-audio-file-decode --example stream_cost
//! ```

use std::io::Cursor;
use std::time::Instant;

use mxm_audio_file::{Bits, Target, encode};
use mxm_audio_file_decode::{AtLimit, Keep, Limits, Stream};

const RATE: u32 = 48_000;
const SECONDS: usize = 60;
const BLOCK: usize = 1_024;
const SEEKS: usize = 2_000;

/// A tone with noise 54 dB down, so FLAC works about as hard as on an acoustic recording: a pure tone
/// would flatter it, and noise near full scale defeats it (at 0.05 it wrote 182 % of the raw size).
fn signal(frames: usize) -> Vec<f32> {
    let mut state = 0x2545_F491u32;
    (0..frames * 2)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let noise = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let frame = (i / 2) as f32;
            (frame * 0.013).sin() * 0.5 + noise * 0.002
        })
        .collect()
}

fn open(bytes: &[u8], extension: &str) -> Stream {
    let limits = Limits::new(usize::MAX, AtLimit::Refuse, Keep::AllUpTo(2));
    Stream::open(
        Box::new(Cursor::new(bytes.to_vec())),
        Some(extension),
        &limits,
    )
    .expect("opens")
}

fn main() {
    let frames = SECONDS * RATE as usize;
    let source = signal(frames);
    let mut buffer = vec![0.0f32; BLOCK * 2];
    println!("{SECONDS} s of 24-bit stereo at {RATE} Hz, read in {BLOCK}-frame blocks, in memory");
    for (target, extension) in [
        (Target::Flac(Bits::TwentyFour), "flac"),
        (Target::Wav(Bits::TwentyFour), "wav"),
    ] {
        let (bytes, _) = encode(&source, 2, RATE, target).expect("encodes");
        let ratio = bytes.len() as f64 / (frames * 2 * 3) as f64;

        // In order, from the start to the end.
        let mut stream = open(&bytes, extension);
        let started = Instant::now();
        let mut read = 0usize;
        loop {
            let got = stream.read(&mut buffer).expect("reads");
            if got == 0 {
                break;
            }
            read += got;
        }
        let elapsed = started.elapsed().as_secs_f64();
        assert_eq!(read, frames);
        let per_second = elapsed / SECONDS as f64;

        // A seek to a drawn frame, then the first block a voice would refill with.
        let mut state = 0x9E37_79B9u32;
        let started = Instant::now();
        for _ in 0..SEEKS {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let at = u64::from(state) % (frames - BLOCK) as u64;
            stream.seek(at).expect("seeks");
            assert_eq!(stream.read(&mut buffer).expect("reads"), BLOCK);
        }
        let per_seek = started.elapsed().as_secs_f64() / SEEKS as f64;

        println!(
            "{target:?}: {:.0}% of the 24-bit size; a second of audio in {:.3} ms ({:.0} streams \
             in real time on one core); a seek and its first block in {:.1} µs",
            ratio * 100.0,
            per_second * 1e3,
            1.0 / per_second,
            per_seek * 1e6,
        );
    }
}
