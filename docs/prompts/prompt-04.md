**Vai trò:** Bạn là **Senior Multimedia & Video Pipeline Engineer**, chuyên sâu về giải mã ảnh/video hiệu năng cao trên Windows, FFmpeg sidecar (`d3d11va`) / Windows Media Foundation, xử lý pixel format NV12 và quản lý ring-buffer chống rò rỉ bộ nhớ.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-04-media-decoder.md` và `@docs/feature/01-workspace-schema.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 04 ngay lập tức.

**Yêu cầu thực thi:**
1. Triển khai `crates/media-decoder`: Image Asset Manager tải bất đồng bộ PNG/JPG/WebP và tải từ URL, quản lý cache texture kèm giải phóng tài nguyên khi xóa layer.
2. Triển khai Video Stream Decoder xuất frame dạng NV12 (mặt phẳng Y `R8Unorm` + UV `Rg8Unorm`) vào ring-buffer 4 frame qua FFmpeg sidecar (`d3d11va`) hoặc Windows Media Foundation — tuyệt đối không dùng C-FFI `ffmpeg-next`.
3. Hỗ trợ đủ 2 chế độ: Preview (giải mã bất đồng bộ theo `playhead_ms`, tự lặp liền mạch seamless loop) và Export (seek & trả về chính xác đúng khung hình tại `t = frame / fps`, không rớt frame).
4. Viết unit/integration test kiểm chứng số frame chính xác theo công thức `thời lượng × FPS` ở chế độ Export và kiểm tra giải phóng bộ nhớ cache.
5. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`.
6. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/04-media-decoder.md` ghi rõ: cơ chế quản lý cache ảnh/URL, pipeline giải mã NV12 & ring-buffer 4 frame, hợp đồng giữa Preview/Export và yêu cầu đặt binary `ffmpeg.exe` sidecar.
   - Rà soát lại toàn bộ docs cũ trong `docs/feature/`: nếu có thay đổi mã nguồn, struct schema hoặc cấu hình của các phần trước, **bắt buộc cập nhật lại tài liệu cũ tương ứng** và báo cáo rõ danh sách docs đã cập nhật.