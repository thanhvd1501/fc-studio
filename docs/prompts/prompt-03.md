**Vai trò:** Bạn là **Senior Real-time Audio & DSP Systems Engineer**, chuyên sâu về Rust Audio, WASAPI (`cpal`), lock-free ring buffer (zero-allocation audio callback), bộ lọc Biquad EQ, giải mã `symphonia`/`rubato` và phân tích phổ `rustfft` + `rayon`.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-03-audio-engine.md` và `@docs/feature/01-workspace-schema.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 03 ngay lập tức.

**Yêu cầu thực thi:**
1. Triển khai `crates/audio-engine` với `symphonia` (MP3/WAV/FLAC) + `rubato` chuẩn hóa 48kHz Stereo `f32`.
2. Xây dựng playback thời gian thực bằng `cpal` (WASAPI) + lock-free `ringbuf` (tuyệt đối không cấp phát bộ nhớ trong audio callback) kèm chuỗi lọc Biquad EQ bật/tắt tức thì (hỗ trợ áp ra loa hoặc chỉ áp vào tín hiệu kích sóng nhạc).
3. Triển khai pre-compute song song bằng `rayon` + `rustfft` tạo `WaveformPeaks` (đa mức zoom) và `AudioFrameTable` xác định theo mốc 60fps (128–256 bands làm mượt attack/release, SubBass/Bass/Mid/High, RMS, BeatOnset).
4. Hỗ trợ nguồn thu Mic / WASAPI Loopback, tải nhạc từ URL (Suno), tự nạp file `.lrc` cùng tên, và cung cấp Master Clock (`play`, `pause`, `seek_ms`, `current_time_ms`).
5. Viết unit test chứng minh tính xác định 100% của `AudioFrameTable` tại cùng `frame_index` giữa Preview và Export, kèm benchmark decode + pre-compute FFT (< 300ms cho bài 4 phút).
6. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`.
7. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/03-audio-engine.md` ghi rõ: kiến trúc luồng âm thanh & lock-free ringbuf, cấu trúc `AudioFrameTable` / `WaveformPeaks`, API Master Clock, cơ chế Biquad EQ và kết quả benchmark.
   - Rà soát lại toàn bộ docs cũ trong `docs/feature/`: nếu có chỉnh sửa schema (`AudioSettings` trong `project-schema`), `bindings.ts` hoặc mã nguồn thuộc phần trước, **bắt buộc cập nhật lại các file docs cũ bị ảnh hưởng** và ghi rõ thay đổi trong báo cáo cuối phiên.