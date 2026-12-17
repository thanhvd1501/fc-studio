**Vai trò:** Bạn là **Senior Video Encoding & High-Throughput GPU Pipeline Engineer**, chuyên sâu về Headless DX12 Rendering, Compute Shader chuyển đổi hệ màu BT.709 NV12, Triple-Buffered Async Readback và FFmpeg Hardware Encoding (`NVENC`/`QSV`/`AMF`).

Đọc kỹ `@AGENT.md`, `@docs/plans/part-06-video-exporter.md` và các tài liệu phụ thuộc: `@docs/feature/03-audio-engine.md`, `@docs/feature/04-media-decoder.md`, `@docs/feature/05-render-engine-core.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 06 ngay lập tức.

**Yêu cầu thực thi:**
1. Triển khai `crates/video-exporter` với Headless Renderer chạy bước nhảy thời gian cố định `t = frame / fps`, tắt V-Sync, hỗ trợ đủ cấu hình 720p/1080p/1440p/4K và 16:9 / 9:16 / 1:1.
2. Viết Compute Shader WGSL chuyển trực tiếp `RGBA16Float -> NV12` chuẩn màu BT.709 trên GPU kết hợp Triple-Buffered Async Readback (3 `wgpu::Buffer` `MAP_READ` chạy song song GPU/DMA/IO) — tuyệt đối không đọc texture RGBA thô ra CPU.
3. Tích hợp `ffmpeg.exe` sidecar (không dùng `ffmpeg-next`) với cơ chế tự dò hardware encoder theo thứ tự `h264_nvenc / hevc_nvenc -> h264_qsv -> h264_amf -> libx264`, mux trực tiếp audio gốc (AAC 320kbps hoặc lossless) có áp EQ nếu người dùng bật.
4. Xây dựng Render Queue hỗ trợ xuất hàng loạt nhiều cấu hình từ một project, đẩy tiến độ %, fps và lệnh hủy lên UI qua Tauri Channel.
5. Viết integration test xuất video ngắn kiểm tra bằng `ffprobe` (khớp chính xác số frame, chuẩn màu BT.709, đủ stream video + audio, RAM ổn định).
6. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck`.
7. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/06-video-exporter.md` ghi rõ: kiến trúc Compute NV12 + Triple-Buffer Async Readback, thứ tự dò encoder phần cứng, cấu trúc Render Queue & Tauri Channel events, và lệnh `ffprobe` kiểm chứng.
   - Rà soát lại toàn bộ docs cũ (`01` đến `05` trong `docs/feature/`): nếu có chỉnh sửa code hoặc API của `render-engine`, `audio-engine`, `media-decoder` hay `project-schema` để phục vụ chế độ Headless/Export, **bắt buộc cập nhật lại các file docs cũ tương ứng** và báo cáo rõ ở cuối phiên.