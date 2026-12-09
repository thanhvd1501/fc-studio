use audio_engine::{decode_bytes, AudioFrameTable};
use std::time::Instant;

fn wav_16bit_stereo_zeros(rate: u32, seconds: usize) -> Vec<u8> {
    let frames = rate as usize * seconds;
    let data_bytes = frames * 2 * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    wav.resize(44 + data_bytes, 0);
    wav
}

fn main() {
    let encoded = wav_16bit_stereo_zeros(48_000, 240);
    let start = Instant::now();
    let audio = decode_bytes(encoded, Some("wav")).expect("synthetic WAV decodes");
    let table = AudioFrameTable::compute(&audio).expect("FFT precompute succeeds");
    let elapsed = start.elapsed();
    println!("decode + 60fps FFT: {:?} ({} frames)", elapsed, table.len());
    if std::env::var_os("AUDIO_ENGINE_BENCH_ASSERT").is_some() {
        assert!(elapsed.as_millis() < 300, "4-minute benchmark exceeded 300 ms: {elapsed:?}");
    }
}
