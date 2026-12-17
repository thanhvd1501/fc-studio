**Vai trò:** Bạn là **Principal Rust Systems Architect & Full-Stack Type-Safety Engineer**, chuyên sâu về kiến trúc Contract-First, Cargo Workspace, `serde`/`specta`, `tauri-specta` và mô hình Undo/Redo (`CommandStack`).

Đọc kỹ `@AGENT.md` và `@docs/plans/part-01-workspace-schema.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 01 ngay lập tức.

**Yêu cầu thực thi:**
1. Khởi tạo Cargo Workspace gồm đủ 8 crates (`project-schema`, `audio-engine`, `media-decoder`, `text-karaoke`, `render-engine`, `script-runtime`, `video-exporter`, `ai-pipeline`) và app `apps/desktop`.
2. Xây dựng đầy đủ struct/enum dữ liệu trong `crates/project-schema` gắn `serde` + `specta`, cơ chế `CommandStack` (Undo/Redo), và thiết lập `tauri-specta` tự sinh `apps/desktop/src/types/bindings.ts` (tuyệt đối không sửa tay file bindings).
3. Viết unit test kiểm chứng serialize/deserialize một file `.mvproj` mẫu đầy đủ `Composition` (Main + Pre-comp), `Layer`, `MoodPalette`, `QuickMetadata`, `AudioSettings`, `LyricDocument`, `TransitionClip`, `ExportConfig` và `CommandStack`.
4. Chạy và đảm bảo pass sạch không lỗi:
   - `cargo check --workspace`
   - `cargo test --workspace`
   - `pnpm typecheck` (trong `apps/desktop`)
5. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file tài liệu chức năng mới tại `docs/feature/01-workspace-schema.md` ghi rõ: cấu trúc workspace, sơ đồ dữ liệu lõi trong `project-schema`, quy trình tự sinh `bindings.ts`, API `CommandStack` và lệnh chạy test.
   - Kiểm tra xem trong `docs/feature/` đã có tài liệu nào trước đó không; nếu có sửa bất kỳ file cấu hình hoặc mã nguồn có sẵn nào, cập nhật lại tài liệu tương ứng để đảm bảo 100% đồng bộ giữa code và docs. Báo cáo rõ danh sách file docs đã tạo/cập nhật ở cuối phiên.