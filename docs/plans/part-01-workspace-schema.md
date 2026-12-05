# Phần 1: Khởi tạo Workspace & Hợp đồng Dữ liệu (`project-schema`)

## 1. Mục tiêu
Dựng cấu trúc Monorepo (Cargo Workspace + Tauri v2 app) và khóa cứng toàn bộ kiểu dữ liệu chung giữa Rust và TypeScript để các phần sau triển khai song song không xung đột kiểu.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 0 (`AGENTS.md`).
- **Ngữ cảnh cần nạp cho AI:** `AGENTS.md` + file này.

## 3. Phạm vi triển khai
1. **Khởi tạo Cargo Workspace** gồm 8 crates trong `crates/`:
   - `project-schema` (không phụ thuộc crate nội bộ nào khác)
   - `audio-engine`, `media-decoder`, `text-karaoke`, `render-engine`, `script-runtime`, `video-exporter`, `ai-pipeline` (tạo khung `lib.rs` rỗng ban đầu)
   - App Tauri v2 tại `apps/desktop` (React 19 + TypeScript + Tailwind + Zustand).
2. **Xây dựng toàn bộ struct cốt lõi trong `crates/project-schema`** gắn `#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]`:
   - `Project`, `Composition` (hỗ trợ `Main Comp` và nhiều `Pre-comp / + Pass`).
   - `Layer`: `id`, `name`, `visible`, `locked`, `blend_mode` (`Normal`, `Screen`, `Add`, `Multiply`, `Overlay`), `start_ms`, `end_ms`, `opacity`, `transform` (`scale`, `x`, `y`, `rotation`), `kind`, `audio_bindings`.
   - `MoodPalette`: bộ màu toàn cảnh đổi 1-click.
   - `QuickMetadata`: Tiêu đề bài hát, Nghệ sĩ/Kênh, kiểu bố cục tiêu đề (6 layout), Ảnh/MP4 nền, Logo.
   - `AudioSettings`: track, bật/tắt EQ, dải băng tần Biquad, chế độ áp dụng EQ.
   - `LyricDocument`: phụ đề & karaoke từng từ (enhanced LRC), cấu hình hoạt họa `In` / `Out` / `Loop`, chất liệu chữ 4K LUX.
   - `TransitionClip`, `ExportConfig` (`16:9`, `9:16`, `1:1`; `720p`, `1080p`, `1440p`, `4K`; `60fps`).
3. **Đồng bộ Rust <-> TS:** Thiết lập `tauri-specta` tự sinh file `apps/desktop/src/types/bindings.ts`.
4. **Undo/Redo:** Xây dựng `CommandStack` chuẩn để quản lý lịch sử chỉnh sửa project.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Unit test serialize/deserialize thành công 1 file mẫu `.mvproj` (JSON) chứa đủ layer, pre-comp, mood và lyric.
- [ ] File `apps/desktop/src/types/bindings.ts` được sinh tự động không lỗi.
- [ ] Pass toàn bộ lệnh:
  ```bash
  cargo check --workspace
  cargo test --workspace
  pnpm --dir apps/desktop typecheck
  ```