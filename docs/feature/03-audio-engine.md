# Part 03 — Audio Engine

`crates/audio-engine` keeps one canonical audio representation for Preview and
Export: interleaved stereo `f32` at 48,000 Hz. File decoding is performed by
Symphonia for MP3, WAV and FLAC; mono and multichannel streams are downmixed to
stereo, and Rubato resamples other rates. Decode, resampling, LRC loading and
HTTP downloads run off the real-time thread. HTTP sources are bounded to 512 MiB
and 45 seconds; Suno share pages are resolved through OpenGraph or `audio_url`
metadata.

## Real-time path

The playback worker owns the producer side of a preallocated `ringbuf` SPSC
queue. It fills device-sized chunks before CPAL invokes the callback. The CPAL
callback owns only the consumer side: it pops samples, converts to the device's
`f32`, `i16` or `u16` format, and writes silence on underrun. It performs no
heap allocation, mutex operation, formatting, logging or file/network I/O.
On Windows CPAL selects the default WASAPI output device. The engine exposes
`PlaybackEngine::play`, `pause`, `seek_ms`, `current_time_ms` and
`stream_error`.

The `MasterClock` stores a canonical 48 kHz sample cursor using atomics. A
paused cursor is stable; play advances from the anchor; seek clamps to the
track duration. Callback commits carry a generation so a stale callback cannot
overwrite a later seek. This same integer timeline is used by Preview and
Export.

`BiquadFilter` implements peak, low/high-pass and shelf coefficients. An
`EqChain` can be toggled without rebuilding the stream. `EqRoute::Output` puts
the chain on speaker output, while `EqRoute::Analysis` applies it only to the
analysis signal. The chain is constructed and validated off-thread; its sample
processing uses caller-owned slices and fixed filter state.

## Deterministic analysis

`AudioFrameTable::compute_with_config` uses a fixed frame index at 60 fps,
zero-padded Hann-window FFT, 128–256 linear bands, and sequential attack/release
smoothing after parallel Rayon FFT work. Each frame contains bands,
SubBass/Bass/Mid/High energy, RMS and BeatOnset. `WaveformPeaks` stores min/max/
RMS peaks at several requested zoom levels for the Canvas timeline. There is no
wall-clock input in either computation; calling the computation twice over the
same PCM is byte-for-byte deterministic and is covered by unit tests.

## Sources and validation

`load_file` searches for a UTF-8 `.lrc` with the same stem. `load_url` supports
HTTP(S), follows bounded redirects and decodes the final media response. CPAL's
input-device API is intentionally kept separate from the playback stream: the
host/default input device can be opened by the capture integration when the
desktop adds a recording command; WASAPI loopback requires selecting a loopback
input endpoint on Windows and is not silently substituted for a microphone.

The current `audio-engine` test suite covers decoder format conversion and
resampling duration, LRC and URL loading, EQ response, callback conversion and
underrun silence, clock seek races, waveform peaks, bounded FFT values and
Preview/Export determinism. In this checkout the suite completes in about
0.04 s after compilation (21 tests). The `decode_fft` example measures a
synthetic four-minute 48 kHz stereo WAV through decode plus 60 fps FFT
precompute. A release build measured **108.7 ms** on this workstation, below
the 300 ms target; debug builds measured about 2.2 s and are not representative
of the acceptance benchmark.
