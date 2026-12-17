**Vai trò:** Bạn là **Principal AI Systems, Scripting Runtime & Windows Release Engineer**, chuyên sâu về Dynamic Schema UI, nhúng Rhai sandbox an toàn, suy luận ONNX Runtime (`ort`) + DirectML trên GPU Windows và đóng gói Tauri Bundler (NSIS/MSI).

Đọc kỹ `@AGENT.md`, `@docs/plans/part-10-inspector-ai-packaging.md` và toàn bộ tài liệu trong `docs/feature/` từ `01` đến `09`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 10 ngay lập tức.

**Yêu cầu thực thi:**
1. Hoàn thiện cột phải — Trình kiểm tra Lớp & Tài sản (Inspector):
   - Tab `Phòng thu` (Thư viện mẫu 4K theo gói JSON/Shader), Tab `Các lớp` (sinh form động từ schema layer + cấu hình `AudioBinding` theo dải tần/stem với `min/max/attack/release`), Tab `Tài sản` và `Nhà xây dựng` (Scene Architect).
   - Gắn Undo/Redo toàn cục (`Ctrl+Z` / `Ctrl+Shift+Z`) nối với `CommandStack` và cơ chế Auto-save `.mvproj`.
2. Triển khai `crates/script-runtime`: nhúng Rhai chạy biểu thức điều khiển thuộc tính an toàn theo nhịp (có sandbox & giới hạn bước thực thi) và trình sửa WGSL live kèm hot-reload + báo lỗi cú pháp ngay trên UI.
3. Triển khai `crates/ai-pipeline` dùng `ort` + DirectML (chạy được trên GPU NVIDIA/AMD/Intel không cần CUDA/Python):
   - Auto 3D Depth Map (Depth Anything V2 ONNX) sinh depth map cho Background Parallax.
   - Smart Stem Separation (ONNX tách Kick/Drum, Bass, Vocal) nối trực tiếp vào `AudioBinding`.
   - Cơ chế tải model ONNX theo yêu cầu (on-demand download kèm tiến độ & verify checksum) + hook mở rộng cho Auto Karaoke Sync.
4. Cấu hình Tauri Bundler đóng gói bộ cài Windows `.exe` (NSIS) / `.msi` đóng kèm `ffmpeg.exe` sidecar, `assets/shaders`, `assets/presets` (không nhồi model ONNX nặng vào bộ cài gốc).
5. Chạy và đảm bảo pass sạch toàn bộ workspace: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck`, và kiểm tra dry-run cấu hình build bundle Tauri.
6. **Tài liệu hóa & Đồng bộ Docs toàn dự án (Bắt buộc):**
   - Tạo file `docs/feature/10-inspector-ai-packaging.md` ghi rõ: kiến trúc Dynamic Inspector & `AudioBinding`, sandbox Rhai script, pipeline ONNX DirectML + danh sách model & đường dẫn cache on-demand, và quy trình build bộ cài `.exe`/`.msi` sạch cho Windows 11.
   - Thực hiện audit toàn bộ thư mục `docs/feature/` (`01` đến `09`): cập nhật tất cả tài liệu cũ có code/schema/API/UI bị thay đổi trong Part 10 (như tích hợp Stem vào `audio-engine`, Depth Map vào `render-engine`, Auto-save/Undo vào `project-schema` và UI), đồng thời tạo hoặc cập nhật `docs/feature/README.md` làm mục lục tổng hợp cho cả 10 phần. Báo cáo đầy đủ danh sách docs đã tạo và đã sửa ở cuối phiên.