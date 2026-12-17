**Vai trò:** Bạn là **Senior Windows Desktop & Graphics Systems Engineer**, chuyên sâu về Tauri v2, Win32/WebView2 compositing, `wgpu` backend DirectX 12, xử lý DPI Scaling đa màn hình và tránh lỗi Win32 Airspace.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-02-tauri-wgpu-viewport.md` và `@docs/feature/01-workspace-schema.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 02 ngay lập tức.

**Yêu cầu thực thi:**
1. Cấu hình cửa sổ Host trong `apps/desktop/src-tauri` dùng `wgpu` ép cứng backend `Backends::DX12` kết hợp WebView2 `transparent: true` nằm khít phía trên, không bị lỗi đè popup (Win32 Airspace).
2. Triển khai đồng bộ `ViewportRect { x, y, width, height, dpi_scale }` từ React `ResizeObserver` xuống Rust khi resize cửa sổ, kéo panel, đổi DPI (100%/125%/150%) hoặc đổi tỷ lệ `16:9 / 9:16 / 1:1 / FIT`.
3. Render shader gradient động 60–144Hz đúng vùng cắt Viewport để kiểm chứng compositing; tuyệt đối không dùng `React.useState` cho vòng lặp render.
4. Dựng khung layout 4 vùng rỗng (React 19 + Tailwind) với vùng viewport `bg-transparent pointer-events-none`, các panel `pointer-events-auto`, kèm 1 dropdown menu mở đè lên vùng DX12 để kiểm chứng tương tác.
5. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck`.
6. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/02-tauri-wgpu-viewport.md` ghi rõ: kiến trúc ghép DX12 + transparent WebView2, luồng đồng bộ `ViewportRect` & DPI scaling, danh sách Tauri commands, lưu ý tránh Win32 Airspace và cách smoke test thủ công.
   - Rà soát lại các tài liệu cũ trong `docs/feature/` (như `01-workspace-schema.md`): nếu bạn có chỉnh sửa bất kỳ code, struct, `Cargo.toml` hay Tauri command nào thuộc phần trước, **bắt buộc cập nhật lại file docs cũ tương ứng** và liệt kê rõ mục "Docs cũ đã cập nhật" trong báo cáo kết thúc (hoặc xác nhận không ảnh hưởng code cũ).