//! Blocking file decoding. All allocations and resampling happen off the audio thread.

use std::{fs::File, io::Cursor, path::Path};

use project_schema::AppError;
use rubato::{FftFixedInOut, Resampler};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{DecoderOptions, CODEC_TYPE_PCM_S16LE},
    errors::Error as DecodeError,
    formats::FormatOptions,
    io::{MediaSource, MediaSourceStream},
    meta::MetadataOptions,
    probe::Hint,
};

use crate::{AudioBuffer, CHANNELS, SAMPLE_RATE};

/// Decode MP3, PCM WAV or FLAC into the engine's 48 kHz interleaved stereo format.
pub fn decode_file(path: impl AsRef<Path>) -> Result<AudioBuffer, AppError> {
    let path = path.as_ref();
    let file = File::open(path).map_err(|error| AppError::new("audio_io", error.to_string()))?;
    decode_source(
        Box::new(file),
        path.extension().and_then(|value| value.to_str()),
    )
}

/// Decode an owned download or in-memory file. The extension is a probe hint only.
pub fn decode_bytes(bytes: Vec<u8>, extension: Option<&str>) -> Result<AudioBuffer, AppError> {
    decode_source(Box::new(Cursor::new(bytes)), extension)
}

fn decode_source(
    source: Box<dyn MediaSource>,
    extension: Option<&str>,
) -> Result<AudioBuffer, AppError> {
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let encoded_len = source.byte_len().unwrap_or(0);
    let stream = MediaSourceStream::new(source, Default::default());
    let options = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &options, &MetadataOptions::default())
        .map_err(decode_error)?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| AppError::new("audio_track", "The file has no default audio track"))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(decode_error)?;
    // The demuxer already supplies interleaved LE samples for ordinary PCM16
    // stereo WAV. Convert those packets directly, avoiding two planar copies.
    let params = &track.codec_params;
    let direct_pcm_rate = params.sample_rate.filter(|rate| {
        *rate > 0
            && params.codec == CODEC_TYPE_PCM_S16LE
            && params.channels.is_some_and(|c| c.count() == CHANNELS)
            && params.bits_per_sample == Some(16)
            && params.bits_per_coded_sample.unwrap_or(16) == 16
    });
    let capacity = if direct_pcm_rate.is_some() {
        params
            .n_frames
            .unwrap_or(0)
            .min(encoded_len / 4)
            .min(16_000_000) as usize
            * CHANNELS
    } else {
        0
    };
    let mut sample_rate = None;
    let mut samples = Vec::with_capacity(capacity);
    let mut conversion = None;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(DecodeError::IoError(error))
                if error.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(error) => return Err(decode_error(error)),
        };
        if packet.track_id() != track_id {
            continue;
        }
        if let Some(rate) = direct_pcm_rate {
            if packet.data.len() % 4 != 0 {
                return Err(AppError::new(
                    "audio_decode",
                    "incomplete stereo PCM packet",
                ));
            }
            samples.extend(
                packet
                    .data
                    .chunks_exact(2)
                    .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0),
            );
            sample_rate = Some(rate);
            continue;
        }
        let decoded = decoder.decode(&packet).map_err(decode_error)?;
        let spec = *decoded.spec();
        if spec.rate == 0 || spec.channels.count() == 0 {
            return Err(AppError::new(
                "audio_format",
                "Audio sample rate and channel count must be nonzero",
            ));
        }
        if sample_rate.is_some_and(|rate| rate != spec.rate) {
            return Err(AppError::new(
                "audio_format",
                "A track cannot change sample rate while decoding",
            ));
        }
        sample_rate = Some(spec.rate);
        if conversion
            .as_ref()
            .is_none_or(|buffer: &SampleBuffer<f32>| {
                buffer.capacity() < decoded.capacity() * spec.channels.count()
            })
        {
            conversion = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }
        let Some(buffer) = conversion.as_mut() else {
            return Err(AppError::new(
                "audio_decode",
                "Unable to initialize sample conversion",
            ));
        };
        buffer.copy_interleaved_ref(decoded);
        append_stereo(buffer.samples(), spec.channels.bits(), &mut samples);
    }
    let rate = sample_rate
        .ok_or_else(|| AppError::new("audio_empty", "The file contains no decoded audio frames"))?;
    if samples.is_empty() {
        return Err(AppError::new(
            "audio_empty",
            "The file contains no decoded audio frames",
        ));
    }
    // A complete stereo packet of i16 samples always yields finite f32 pairs.
    // All other codecs still pass through AudioBuffer's validation.
    if direct_pcm_rate == Some(SAMPLE_RATE) {
        return Ok(AudioBuffer { samples });
    }
    if rate == SAMPLE_RATE {
        AudioBuffer::new(samples)
    } else {
        let source = AudioBuffer::new(samples)?;
        AudioBuffer::new(resample_stereo(source.samples(), rate)?)
    }
}

fn decode_error(error: DecodeError) -> AppError {
    AppError::new("audio_decode", error.to_string())
}

/// Symphonia's channel samples follow the ascending channel-mask order. Keep stereo
/// bit-identical; distribute centre/rear channels at -3 dB and LFE at -6 dB.
/// Normalize each output's weights to preserve headroom on multichannel material.
fn append_stereo(input: &[f32], channel_mask: u32, output: &mut Vec<f32>) {
    let channels = channel_mask.count_ones() as usize;
    if channels == 1 {
        output.reserve(input.len() * CHANNELS);
        for &sample in input {
            output.extend_from_slice(&[sample, sample]);
        }
        return;
    }
    if channels == CHANNELS {
        output.extend_from_slice(input);
        return;
    }
    let mut weights = [(0.0_f32, 0.0_f32); 32];
    let mut count = 0;
    let mut totals = (0.0_f32, 0.0_f32);
    for bit in 0..32 {
        if channel_mask & (1 << bit) == 0 {
            continue;
        }
        // WAVE/Symphonia ordering: FL, FR, FC, LFE, RL, RR, FLC, FRC,
        // RC, SL, SR, followed by height channels.
        let weight = match bit {
            0 => (1.0, 0.0),
            1 => (0.0, 1.0),
            3 => (0.5, 0.5),
            4 | 6 | 9 => (std::f32::consts::FRAC_1_SQRT_2, 0.0),
            5 | 7 | 10 => (0.0, std::f32::consts::FRAC_1_SQRT_2),
            _ => (
                std::f32::consts::FRAC_1_SQRT_2,
                std::f32::consts::FRAC_1_SQRT_2,
            ),
        };
        weights[count] = weight;
        totals.0 += weight.0;
        totals.1 += weight.1;
        count += 1;
    }
    output.reserve(input.len() / channels * CHANNELS);
    for frame in input.chunks_exact(channels) {
        let mut stereo = (0.0, 0.0);
        for (&sample, &(left, right)) in frame.iter().zip(&weights[..channels]) {
            stereo.0 += sample * left;
            stereo.1 += sample * right;
        }
        output.extend_from_slice(&[stereo.0 / totals.0.max(1.0), stereo.1 / totals.1.max(1.0)]);
    }
}

/// Offline FFT resampling with explicit delay removal and an exact rounded frame
/// count. Zero-padded flush frames never leak into the returned song duration.
pub(crate) fn resample_stereo(input: &[f32], input_rate: u32) -> Result<Vec<f32>, AppError> {
    if input_rate == 0 || input.len() % CHANNELS != 0 {
        return Err(AppError::new(
            "audio_format",
            "Invalid stereo resampler input",
        ));
    }
    if input_rate == SAMPLE_RATE {
        return Ok(input.to_vec());
    }
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let mut resampler =
        FftFixedInOut::<f32>::new(input_rate as usize, SAMPLE_RATE as usize, 1024, CHANNELS)
            .map_err(|error| AppError::new("audio_resample", error.to_string()))?;
    let input_frames = resampler.input_frames_next();
    let mut block = vec![vec![0.0_f32; input_frames]; CHANNELS];
    let mut resampled = resampler.output_buffer_allocate(true);
    let source_frames = input.len() / CHANNELS;
    let target_frames = ((source_frames as u128 * SAMPLE_RATE as u128 + input_rate as u128 / 2)
        / input_rate as u128) as usize;
    let delay = resampler.output_delay();
    let mut produced = 0;
    let mut position = 0;
    let mut output = Vec::with_capacity(target_frames * CHANNELS);
    while output.len() < target_frames * CHANNELS {
        for channel in &mut block {
            channel.fill(0.0);
        }
        let available = source_frames.saturating_sub(position).min(input_frames);
        for index in 0..available {
            block[0][index] = input[(position + index) * CHANNELS];
            block[1][index] = input[(position + index) * CHANNELS + 1];
        }
        position += available;
        let (_, written) = resampler
            .process_into_buffer(&block, &mut resampled, None)
            .map_err(|error| AppError::new("audio_resample", error.to_string()))?;
        let start = delay.saturating_sub(produced).min(written);
        let remaining = target_frames - output.len() / CHANNELS;
        let end = written.min(start + remaining);
        for index in start..end {
            output.extend_from_slice(&[resampled[0][index], resampled[1][index]]);
        }
        produced += written;
    }
    Ok(output)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn wav(rate: u32, channels: u16, frames: usize) -> Vec<u8> {
        let bytes = frames as u32 * channels as u32 * 2;
        let mut wav = Vec::with_capacity(44 + bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&bytes.to_le_bytes());
        for index in 0..frames {
            for channel in 0..channels {
                let sample = ((index as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin()
                    * (12000.0 - channel as f32 * 1000.0)) as i16;
                wav.extend_from_slice(&sample.to_le_bytes());
            }
        }
        wav
    }

    #[test]
    fn pcm_stereo_preserves_samples_and_length() {
        let audio = decode_bytes(wav(48_000, 2, 4800), Some("wav")).expect("valid PCM WAV");
        assert_eq!(audio.frames(), 4800);
        assert_eq!(audio.duration_ms(), 100);
        assert_ne!(audio.samples()[2], audio.samples()[3]);
    }

    #[test]
    fn mono_resamples_to_exact_stereo_duration() {
        for rate in [8_000, 22_050, 44_100, 96_000] {
            let audio =
                decode_bytes(wav(rate, 1, rate as usize / 10), None).expect("mono resampling");
            assert_eq!(audio.frames(), 4800, "sample rate {rate}");
            assert!(audio
                .samples()
                .chunks_exact(2)
                .all(|frame| frame[0].to_bits() == frame[1].to_bits()));
            assert!(audio.samples().iter().all(|sample| sample.is_finite()));
        }
    }

    #[test]
    fn very_short_input_flushes_without_padding_duration() {
        let audio = decode_bytes(wav(44_100, 1, 1), Some("wav")).expect("one source frame");
        assert_eq!(audio.frames(), 1);
    }

    #[test]
    fn corrupt_files_and_invalid_resampler_inputs_return_errors() {
        assert!(decode_bytes(vec![0, 1, 2, 3], Some("mp3")).is_err());
        assert!(decode_bytes(wav(48_000, 2, 0), Some("wav")).is_err());
        assert!(resample_stereo(&[0.0], 44_100).is_err());
        assert!(resample_stereo(&[0.0, 0.0], 0).is_err());
    }

    #[test]
    fn multichannel_downmix_is_bounded_and_centres_are_balanced() {
        let mut output = Vec::new();
        append_stereo(&[1.0; 6], 0b11_1111, &mut output);
        assert_eq!(output, vec![1.0, 1.0]);
        output.clear();
        append_stereo(&[0.0, 0.0, 1.0, 0.0, 0.0, 0.0], 0b11_1111, &mut output);
        assert_eq!(output[0], output[1]);
        assert!(output[0] > 0.0);
    }
}
