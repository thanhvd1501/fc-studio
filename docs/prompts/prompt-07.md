**Vai trò:** Bạn là **Principal Desktop UI & High-Performance Canvas Engineer**, chuyên sâu về React 19, TypeScript, Tailwind CSS, Zustand, Tauri Binary Channel và xây dựng Timeline HTML5 Canvas 2D mượt 60–144fps không re-render DOM.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-07-ui-core-timeline.md` và các tài liệu phụ thuộc: `@docs/feature/01-workspace-schema.md`, `@docs/feature/02-tauri-wgpu-viewport.md`, `@docs/feature/03-audio-engine.md`, `@docs/feature/06-video-exporter.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 07 ngay lập tức.

**Yêu cầu thực thi:**
1. Xây dựng khung UI Studio hoàn chỉnh trong `apps/desktop`:
   - Top Bar: 5 tab không gian làm việc (`Nhanh`, `Âm thanh`, `Viz`, `Đầu đề`, `FX`), bộ chuyển nhanh Master Preset ở giữa, nút toggle Inspector phải, công tắc EQ, nút Xuất video.
   - Viewport Control Bar & Status Bar: tỷ lệ (`16:9`, `9:16`, `1:1`, `FIT`), độ phân giải (`720p`, `1080p`, `1440p`, `4K`), Undo/Redo, Reset, FPS thực tế và thanh trạng thái đáy.
2. Triển khai Timeline đa lớp trên HTML5 Canvas 2D:
   - Thanh tab Comp (`Main Comp` + `+ Pass`), điều khiển Play/Pause, Jump Start/End, Zoom, `+ Thêm lớp`.
   - Cột trái quản lý danh sách Layer (ẩn/hiện, khóa, BlendMode, kéo sắp xếp, xóa).
   - Vùng Canvas 2D vẽ thước thời gian, sóng `WaveformPeaks`, kim chạy `playhead_ms` và thanh clip hỗ trợ kéo di chuyển + kéo 2 đầu cắt `start_ms..end_ms`.
3. Triển khai Tab `Âm thanh` (Audio Library): danh sách nhạc, tìm kiếm, kéo thả MP3/WAV/FLAC, nạp từ Suno/Mic và hiển thị trạng thái file `.lrc`.
4. Ràng buộc hiệu năng bắt buộc: nhận `playhead_ms` + VU meter qua Tauri Binary Channel tần suất ≤ 60Hz và vẽ trực tiếp bằng `requestAnimationFrame` lên Canvas 2D — tuyệt đối không dùng `React.useState` trong vòng lặp 60fps+.
5. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck` (kèm kiểm thử hiệu năng với 40 layer clip).
6. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/07-ui-core-timeline.md` ghi rõ: cây component UI, kiến trúc Zustand store & Tauri Binary Channel, cơ chế Canvas 2D Timeline (hit-testing/scrubbing/zoom không trigger React re-render) và danh sách phím tắt.
   - Rà soát lại toàn bộ docs cũ (`01` đến `06` trong `docs/feature/`): nếu có chỉnh sửa layout/Tauri commands từ Part 02, API audio từ Part 03, export events từ Part 06 hoặc `project-schema`/`bindings.ts`, **bắt buộc cập nhật lại các file docs cũ bị ảnh hưởng** và báo cáo rõ danh sách đã sửa.