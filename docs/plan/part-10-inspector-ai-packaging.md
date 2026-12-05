# Phần 10: Inspector Sâu, Script Tùy chỉnh, AI Cục bộ & Đóng gói

## 1. Mục tiêu
Hoàn thiện các công cụ nâng cao cho người dùng chuyên nghiệp, mở khóa lợi thế AI chạy GPU cục bộ trên Windows (DirectML) và đóng gói bộ cài hoàn chỉnh.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Hoàn thành Phần 7, Phần 8, Phần 9.

## 3. Phạm vi triển khai (`script-runtime`, `ai-pipeline`, `apps/desktop`)
1. **Cột phải — Trình kiểm tra Lớp & Tài sản (Inspector):**
   - **Phòng thu (Thư viện mẫu 4K):** Trình duyệt các gói tài sản JSON/Shader (`Atmosphere Pro`, `Hạt cao cấp`, `Mạng xã hội 4K`, `Bản ballad và bolero`, `Ánh sáng & Laser`, `Phổ`, `HUD & Đồng hồ đo`).
   - **Các lớp & Thuộc tính sâu:** Sinh form chỉnh tham số động từ schema layer + giao diện gắn `AudioBinding` (chọn dải tần/stem → gắn vào bất kỳ thông số nào kèm `min`/`max`/`attack`/`release`).
   - **Script / Shader tùy chỉnh (`crates/script-runtime`):** Tích hợp **Rhai** (biểu thức điều khiển thuộc tính theo nhịp an toàn) và trình sửa code WGSL kèm hot-reload + báo lỗi cú pháp.
   - **Tài sản** & **Nhà xây dựng (Scene Architect)** kèm Undo/Redo toàn cục (`Ctrl+Z` / `Ctrl+Shift+Z`) và Auto-save `.mvproj`.
2. **AI Cục bộ GPU Windows (`crates/ai-pipeline` dùng `ort` + DirectML):**
   - **Auto 3D Depth Map:** Chạy model Depth Anything V2 (ONNX) trên mọi GPU Windows (NVIDIA/AMD/Intel) để sinh depth map từ ảnh nền tĩnh trong ~0.5–1 giây.
   - **Smart Stem Separation:** Chạy model tách stem (ONNX) tách riêng track Kick/Drum, Bass và Vocal để gắn vào `AudioBinding`.
   - **Auto Karaoke Sync (Tùy chọn mở rộng):** Căn mốc thời gian lời bài hát tiếng Việt từ track Vocal.
3. **Đóng gói Windows:**
   - Cấu hình Tauri Bundler đóng gói `.exe` (NSIS) / `.msi` kèm sẵn `ffmpeg.exe` sidecar, `assets/shaders`, `assets/presets` và cơ chế tải model ONNX theo yêu cầu (*on-demand download*).

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Chạy ứng dụng từ bộ cài `.exe` trên máy Windows 11 sạch (không có Rust, Python, CUDA Toolkit).
- [ ] Tạo 3D Depth bằng AI DirectML, chỉnh sửa layer + karaoke, xếp hàng xuất batch cùng lúc 16:9 4K và 9:16 1080p thành công không lỗi.
- [ ] Pass `cargo check --workspace`, `cargo test --workspace`, `pnpm --dir apps/desktop typecheck`.