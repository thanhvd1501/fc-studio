# Phần 3: Lõi Âm thanh, Biquad EQ & Phân tích FFT Xác định (`audio-engine`)

## 1. Mục tiêu
Xây dựng hệ thống âm thanh độ trễ thấp (WASAPI) cho Preview và cung cấp dữ liệu phổ tần số xác định tuyệt đối (*deterministic*) cho từng khung hình Export.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 1 (`project-schema`).
- **Có thể chạy song song với:** Phần 2, Phần 4.

## 3. Phạm vi triển khai (`crates/audio-engine`)
1. **Decoder & Resampler:**
   - Dùng `symphonia` giải mã MP3/WAV/FLAC + `rubato` chuẩn hóa về `48kHz Stereo f32`.
2. **Real-time Playback & Biquad EQ:**
   - Dùng `cpal` (WASAPI) kết hợp lock-free `ringbuf` (tuyệt đối không cấp phát bộ nhớ trong audio callback).
   - Chèn chuỗi lọc Biquad EQ bật/tắt tức thì, hỗ trợ 2 chế độ: áp vào cả âm thanh phát ra hoặc chỉ áp vào tín hiệu kích sóng nhạc.
3. **Offline Feature Pre-compute (Deterministic):**
   - Dùng `rayon` + `rustfft` quét toàn bài hát ngay khi nạp file, xuất 2 bảng cache:
     - `WaveformPeaks`: dữ liệu đỉnh sóng đa mức zoom cho Timeline Canvas 2D.
     - `AudioFrameTable`: mảng chuẩn theo mốc 60fps gồm 128–256 băng tần FFT đã làm mượt (`attack`/`release`), năng lượng `SubBass` / `Bass` / `Mid` / `High`, `RMS` và `BeatOnset`.
4. **Nguồn âm thanh mở rộng:**
   - Hỗ trợ thu âm trực tiếp (Mic và WASAPI Loopback), tải nhạc từ URL (Suno), tự động tìm/đọc file `.lrc` cùng tên.
5. **Master Clock:**
   - Cung cấp API `play()`, `pause()`, `seek_ms(u64)`, `current_time_ms()` làm đồng hồ chuẩn cho toàn app.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Unit test chứng minh cùng một `frame_index`, `AudioFrameTable` trả ra dữ liệu giống nhau 100% giữa Preview và Export.
- [ ] Benchmark decode + pre-compute FFT bài hát 4 phút dưới 300ms.
- [ ] Phát nhạc WASAPI và seek liên tục không rè tiếng, không crash.
- [ ] Pass `cargo check --workspace` và `cargo test -p audio-engine`.