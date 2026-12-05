# Phần 6: Pipeline Xuất Video 4K Siêu tốc (`video-exporter`)

## 1. Mục tiêu
Khóa cứng tính năng cốt lõi nhất — xuất video MP4 chuẩn 1080p/1440p/4K 60fps nhanh hơn nhiều lần thời gian thực, khớp tiếng tuyệt đối và không bao giờ tràn RAM.

> **Cột mốc bắt buộc:** Phải hoàn thành và kiểm chứng xong Phần 6 trước khi triển khai Phần 7, 8, 9.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 3 (`audio-engine`), Phần 4 (`media-decoder`), Phần 5 (`render-engine`).

## 3. Phạm vi triển khai (`crates/video-exporter`)
1. **Headless Renderer:**
   - Khởi tạo target offscreen theo độ phân giải xuất (`1920x1080`, `2560x1440`, `3840x2160`, `1080x1920`), tắt V-Sync, bước nhảy thời gian cố định $t = \frac{\text{frame}}{\text{fps}}$.
2. **Compute Shader `RGBA16F -> NV12`:**
   - Chuyển đổi thẳng trên GPU theo hệ màu **BT.709** (giảm 62.5% dung lượng đọc VRAM).
3. **Triple-Buffered Async Readback:**
   - Vòng đệm 3 `wgpu::Buffer` (`MAP_READ`) chạy song song: GPU vẽ frame $N+2$, DMA đọc frame $N+1$, thread I/O đẩy frame $N$ vào `stdin` của `ffmpeg.exe`.
4. **FFmpeg Sidecar & Hardware Auto-Detect:**
   - Tự kiểm tra phần cứng máy lúc mở app và ưu tiên encoder: `h264_nvenc` / `hevc_nvenc` → `h264_qsv` → `h264_amf` → `libx264`.
   - Mux trực tiếp track audio gốc (AAC 320kbps hoặc lossless), có áp bộ lọc EQ nếu người dùng bật.
5. **Render Queue (Batch Export):**
   - Hàng đợi xuất nền cho phép xếp nhiều cấu hình cùng lúc (VD: 16:9 4K YouTube + 9:16 1080p TikTok từ 1 project).
   - Đẩy tiến độ %, tốc độ fps và xử lý nút Hủy qua Tauri Binary Channel.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Xuất thành công video dài 3 phút ở 1080p60 và 4K60.
- [ ] Kiểm tra bằng `ffprobe`: khớp chính xác số frame, chuẩn màu BT.709, âm thanh khớp nhịp đến giây cuối cùng.
- [ ] RAM giữ phẳng suốt quá trình xuất (không tăng tuyến tính theo thời lượng).
- [ ] Pass `cargo check --workspace` và `cargo test -p video-exporter`.