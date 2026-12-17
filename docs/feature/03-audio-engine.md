# Part 03 — Audio engine

## Loading and preparation

Use `load_file` for a local MP3, WAV or FLAC. It also reads a UTF-8 `.lrc` file with the same stem when present. `load_url` accepts HTTP(S) audio and resolves Suno-style pages containing OpenGraph audio or `audio_url` metadata. The HTTP client caps each response at 512 MiB with a 45-second request timeout.

Symphonia decodes packets, the decoder maps channels to stereo, and Rubato resamples to interleaved 48 kHz `f32`. Run loading and `PreparedTrack::new(track, &settings)` on a background thread. The prepared track owns its source PCM, analysis and timeline peaks.

## Playback, EQ and Master Clock

Construct `MasterClock::from_duration_frames(audio.frames() as u64)` and pass it with the stereo PCM to `PlaybackEngine::try_new`. The worker interpolates canonical frames at the default output device rate. It queues complete stereo frames tagged with the seek generation and next source position in a preallocated SPSC ring. The CPAL callback consumes matching frames and updates the clock atomically. It allocates no heap memory and performs no blocking locks or I/O. Underruns produce silence and freeze the cursor. The final consumed frame stops playback.

- `play()` resumes from the current sample.
- `pause()` preserves queued audio and freezes the clock.
- `seek_ms(ms)` clamps to the track, increments the generation and invalidates queued frames from previous seeks.
- `current_time_ms()` reads the consumed 48 kHz sample position in integer milliseconds.

`PlaybackEngine::set_eq(&settings)` validates up to 16 bands outside the callback. The worker maintains independent left/right biquad histories and resets them on seek. Track mode applies EQ to analysis only. Global and Master modes also apply it to the speakers. The ring carries dry and routed samples so `PlaybackEngine::set_eq_enabled` selects the signal immediately, including frames already queued. With configured bands, `PreparedTrack::new` computes both dry and filtered analysis tables. Call `PreparedTrack::set_eq_enabled` on the same toggle to switch the table in constant time. Prepare a new track analysis when band coefficients change.

## Deterministic caches

`AudioFrameTable` stores the analysis fps, sample rate, FFT size, band count and an ordered vector of frames. At the default 60 fps each frame begins 800 stereo sample frames after the preceding one. Rayon workers share a Hann window and a RustFFT plan and reuse their own FFT input and scratch space. The last window is zero padded. Each frame holds 128–256 linear spectral bands, four energy values computed directly from FFT bins (boundaries at 60, 250 and 2000 Hz), stereo RMS and beat onset. Attack/release smoothing and positive spectral changes are computed in frame order.

Preview can query `frame_for_time_ms`; Export uses `frame(frame_index)`. Both read the same immutable data. `WaveformPeaks` stores levels with min, max and RMS envelopes over both channels of the original PCM. The default levels request 256, 1024, 4096 and 16384 bins, capped by the source length.

## Microphone and loopback

`CaptureEngine::try_new(CaptureSource::Microphone, capacity_frames)` opens the default input. On Windows, `WasapiLoopback` opens an input stream on the default **output** endpoint using its mix format. CPAL enables WASAPI loopback for that render device. The callback converts input to stereo pairs in a bounded SPSC ring and drops whole frames on overflow. `read_interleaved` returns a sample count into caller-owned storage at `sample_rate()`; mono input is duplicated and multichannel input uses the first pair.

## Verification

`cargo test -p audio-engine` covers decode/resample, sources, callback transport, EQ table switching, waveform and frame determinism. To exercise continuous seek and check for captured audio on a Windows render endpoint, run `cargo test -p audio-engine seek_while_playing_on_wasapi -- --ignored`. The hardware test plays a quiet 440 Hz tone.

Run the release benchmark from the repository root with the time limit enabled.

```powershell
$env:AUDIO_ENGINE_BENCH_ASSERT = '1'
cargo run --release -p audio-engine --example decode_fft
```

The timed section decodes a four-minute 48 kHz stereo 16-bit WAV with two tones and builds all 14400 default FFT frames. Fixture construction is outside the timer.

Five consecutive release runs on the Windows workstation after workspace tests completed took **84.5, 165.3, 92.1, 118.6 and 89.9 ms** (median **92.1 ms**). Each run used a fresh process with the 300 ms assertion enabled. This measurement covers the PCM16 WAV fixture. A run of the preceding build concurrent with other checks took 618 ms.

The workspace checks and desktop typecheck passed. The audio crate passed 22 automatic tests. The separate WASAPI hardware test passed six seeks and detected a signal on loopback; it does not measure audible clicks.

Part 05 accepts an optional `&AudioFrameTable` in `render_engine::graph::plan_frame`. It maps composition time to the analysis frame, copies up to 256 bands, zero-fills remaining slots, then appends the six beat metrics for the GPU.

## Part 07 desktop integration

The desktop owns PlaybackEngine on an audio worker, sharing MasterClock with editor transport. Local/Suno imports reuse load_file/load_url and compute WaveformPeaks once. LRC presence is shown in AudioLibrary. EQ controls send AudioSettings to the worker; source PCM peak meters are sent through the editor binary channel. Mic uses editor_mic/editor_mic_stop and the existing CaptureEngine on an owning worker; stereo WAV files are stored under application data recordings and imported normally. Undo/redo reloads changed audio tracks. Capture is bounded to ten minutes and reports device errors. No audio-engine public API changes were needed.

## Part 08 integration

Preview and export share AudioFrameTable::filtered for the EQ spectrum. The editor caches the dry and filtered tables and selects the active table for each frame. Disabling project audio suppresses shader analysis in both paths.

## Part 10 integration

`automation::envelope` samples the FFT table or a native UMX1 file of normalized drum, bass and vocal magnitudes at 44,100 / 1,024 Hz. It reconstructs exponential attack and release over six time constants at the requested timestamp. A seek needs no previous render state. The separation worker reads a shared stereo PCM snapshot. Playback and the WASAPI callback do no inference. See [Part 10](10-inspector-ai-packaging.md).


### EQ trong giao diện

Nút **EQ** trên thanh công cụ mở bảng cân bằng âm thanh. Chọn một trong 18 mẫu (10 mẫu Thông dụng và 8 mẫu Remix / EDM), hoặc dựng đường cong với tối đa 16 dải bell (peaking). Mỗi dải có công tắc riêng, tần số 20–20.000 Hz, mức tăng/cắt −18 đến +18 dB và Q từ 0,15 đến 12. Q thấp tác động lên dải rộng; Q cao tác động quanh vùng hẹp. Đồ thị biểu thị đáp tuyến của các bộ lọc, không phải phổ của bài nhạc đang phát.

- Nhóm **Remix / EDM** gồm Deep House, Warehouse Techno, Trance / Progressive, Drum & Bass, Dubstep / Bass Music, Future Bass, Hardstyle và Vocal Remix. Đây là các điểm xuất phát để cân chỉnh bản thu có sẵn, không phải hiệu ứng biến đổi thể loại. App không tự giới hạn đỉnh sau EQ; nếu bản gốc đã rất lớn, hãy giảm mức tăng và so sánh bằng Bypass.
- **Âm thanh và phổ nhạc** điều chỉnh âm khi phát và xuất, đồng thời tác động đến hình phổ. **Chỉ phổ nhạc** giữ nguyên tiếng nhưng thay đổi hình phổ ở cả bản xem trước lẫn video xuất.
- **Bypass** tắt lọc để nghe so sánh A/B, không mất cấu hình. **Đưa tất cả về 0 dB** giữ tần số, Q và trạng thái của từng dải. Chọn mẫu thay các dải hiện có, có thể **Undo / Redo**; cấu hình lưu cùng dự án.
- Kéo thanh chỉnh cập nhật đường cong ngay, thả tay mới lưu một lần. Tiếng phát dùng bộ lọc mới sau khi xác nhận; phần phổ xử lý ở luồng nền, bỏ qua các thay đổi cũ còn chờ. Bản xuất luôn tính phổ từ cấu hình đã lưu hiện tại.

### DJ / Nhạc sàn

Mở **Âm thanh → DJ / Nhạc sàn** để chọn **DJ / Club**, **Nonstop**, **Festival**, **Bass Room** hoặc **After Hours**. Đây là hiệu ứng xử lý một bài nhạc có sẵn: nén động, nhún theo những cú bass phát hiện trong bài, độ rộng stereo, drive mềm và tiếng vang ngắn khác nhau theo mẫu. **Cường độ** pha hiệu ứng; **Bypass** so sánh với âm thanh đang dùng (kể cả EQ nếu đã bật) và giữ lại cấu hình.

Không thay đổi BPM, cao độ, điểm đầu/cuối, lời hát hoặc mốc timeline; không ghép bài tự động. Dự án lưu trạng thái, mẫu và cường độ, hỗ trợ Undo/Redo. Thiết lập chỉ-phổ của EQ vẫn chỉ thay phổ.

Rust dùng cùng bộ xử lý PCM stereo 48 kHz cho loa khi xem trước, FFT và MP4. Sau khi chọn mẫu, phần nghe thử ban đầu dùng tín hiệu cũ không qua DJ cho đến khi xử lý nền xong. DSP không trộn âm thanh từ nguồn khác và giữ độ dài mẫu. Khi xuất, FFmpeg nhận đúng bản PCM đã xử lý trước khi mã hóa. Giới hạn đỉnh mẫu ở 0,84 (khoảng -1,5 dBFS) để chừa khoảng cho bộ mã hóa; đây không phải cam kết true-peak AAC.

#### Điều khiển nâng cao và WAV remix

- **Bass**, **Drive**, **Pump** và **Echo** chỉnh riêng độ mạnh của từng hiệu ứng từ 0 đến 200% so với mẫu. Để 100% giữ nguyên âm thanh của mẫu cũ. **Cân mức A/B** chỉ giảm mức trung bình của phần đã xử lý nếu nó lớn hơn bản đối chiếu; không nâng tiếng nhỏ và không thay thế limiter.
- **Tempo bản remix** dùng [FFmpeg atempo](https://ffmpeg.org/ffmpeg-filters.html#atempo) để đổi tốc độ trong khoảng **80–125%** mà giữ cao độ. BPM là gợi ý, có thể nhập tay; không được dùng như một nhịp khóa tuyệt đối. Điều chỉnh tempo ở đây chưa thay đổi timeline hay bản đang phát.
- **Tạo WAV remix** ghi một tệp stereo **48 kHz / 24-bit**, tối đa 15 phút, tại nơi người dùng chọn và không ghi đè bài gốc hay tệp đã có. WAV ghi sẵn hiệu ứng DJ, EQ có tác dụng lên tiếng và gain đang đặt; EQ chỉ-phổ không ghi vào WAV. Có thể nghe một đoạn tối đa 20 giây ngay từ file này, không cần xuất video.
- **Dùng bản remix** lấy đúng WAV đã tạo làm track để preview và xuất. Nền và cấu hình visualizer vẫn giữ. Với cảnh không có mốc dựng, thời lượng theo WAV. Với dự án có lời, cảnh con hoặc clip đã đặt mốc, chỉ thay bài sau xác nhận: mốc cũ giữ nguyên, cảnh chỉ kéo dài nếu WAV dài hơn. Lời cũ có thể không còn khớp nhịp hoặc còn đoạn trống cuối cảnh. **Undo** lấy lại đường dẫn, thời lượng và các cài đặt trước đó; không xóa WAV đã lưu. Không tự ghép nhiều bài hoặc đổi khóa nhạc độc lập.

### Bàn DJ hai deck

Vào **Âm thanh → Mở bàn DJ** và chọn hai tệp nhạc cục bộ (A/B). Mỗi deck có phát/tạm dừng, tua, đặt/về Cue, âm lượng kênh, EQ Bass/Mid/Treble ±9 dB và tempo 85–115% giữ tông trên bộ phát hỗ trợ. Crossfader A ↔ B chuyển với đường cong công suất không đổi. Tín hiệu hai deck trộn vào một đầu ra stereo, có âm lượng tổng và giới hạn đỉnh mềm; đồng hồ kênh đo trước crossfader, đồng hồ tổng đo sau giới hạn đỉnh.

Bàn DJ là nơi nghe/trộn riêng, không đổi bài trong timeline, tệp nguồn, EQ dự án hay WAV Remix đã tạo. Phát deck sẽ tạm dừng timeline; đóng bàn hoặc quay lại phát timeline sẽ dừng deck. Chỉ nạp tệp do người dùng trực tiếp chọn, không tải lên mạng. Bộ phát dùng định dạng WebView hỗ trợ; nếu tệp nén không mở được, hãy dùng WAV/MP3. Không tự nối bài, sync, scratch hay ghi/xuất bản phối của bàn DJ trong bản này. Luồng **Tempo bản remix** vẫn xuất WAV riêng cho một bài.

Mixer dùng [Web Audio](https://www.w3.org/TR/webaudio/) với hai MediaElementAudioSourceNode và một đầu ra. Tempo sử dụng [playbackRate và preservesPitch](https://html.spec.whatwg.org/multipage/media.html#dom-media-preservespitch).

