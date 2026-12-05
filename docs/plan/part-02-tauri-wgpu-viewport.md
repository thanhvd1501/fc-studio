# Phần 2: Vỏ Tauri v2 & Ghép Viewport Native `wgpu` DirectX 12

## 1. Mục tiêu
Giải quyết rủi ro kỹ thuật lớn nhất trên Windows ngay từ đầu — ghép bề mặt render DirectX 12 chạy mượt bên dưới lớp giao diện React trong suốt mà không bị lỗi đè popup (Win32 Airspace).

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 1 (`project-schema`, khung `apps/desktop`).
- **Có thể chạy song song với:** Phần 3, Phần 4.

## 3. Phạm vi triển khai
1. **Host Window & `wgpu` DX12 (`apps/desktop/src-tauri`):**
   - Khởi tạo `wgpu::Instance` ép buộc `Backends::DX12` trên Windows.
   - Cấu hình WebView2 với `transparent: true` nằm khít phía trên bề mặt render DX12.
2. **Đồng bộ vùng cắt Viewport:**
   - Định nghĩa struct `ViewportRect { x, y, width, height, dpi_scale }`.
   - Dùng `ResizeObserver` bên React gửi `ViewportRect` xuống Rust mỗi khi co giãn cửa sổ, kéo chia panel, đổi DPI màn hình hoặc đổi tỷ lệ `16:9 / 9:16 / 1:1 / FIT`.
3. **Shader Test Compositing:**
   - Vẽ tạm 1 WGSL shader gradient chuyển động mượt ở 60–144Hz đúng bên trong khung `ViewportRect`.
4. **Khung Layout 4 vùng rỗng (React + Tailwind):**
   - Top Bar, Left Panel, Bottom Timeline, Right Inspector (`pointer-events-auto`).
   - Vùng Center Viewport (`bg-transparent pointer-events-none`).
   - Tạo 1 menu dropdown giả mở đè qua vùng Viewport để kiểm thử Z-order / Airspace.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Mở app dưới 1 giây; kéo resize cửa sổ và chuyển qua màn hình khác DPI Scaling (100% / 125% / 150%) không bị đen màn hình hay lệch tọa độ.
- [ ] Dropdown menu của React hiển thị nổi rõ lên trên vùng video DX12 và click được bình thường.
- [ ] Pass `cargo check --workspace`, `cargo test --workspace`, `pnpm --dir apps/desktop typecheck`.