# Phần 8: Thư viện Shader, Master Presets & Tab Nhanh / Viz / FX

## 1. Mục tiêu
Lấp đầy các hiệu ứng thị giác cốt lõi theo hướng **Data-Driven** (Shader WGSL tổng quát + Preset JSON) để dễ mở rộng lên hàng trăm mẫu mà không cần sửa code Rust.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 5 (`render-engine`), Phần 6 (`video-exporter`).
- **Có thể chạy song song với:** Phần 7, Phần 9.

## 3. Phạm vi triển khai (`assets/shaders`, `assets/presets`, `render-engine`, `apps/desktop`)
1. **Gói Shader Visualizer WGSL:**
   - `radial_bars.wgsl` (128–144 thanh phổ hướng tâm & vòng hào quang Bass Halo).
   - `silk_oscilloscope.wgsl` (sóng lụa SDF chống răng cưa + feedback trail gradient).
   - `dot_matrix_3d.wgsl` (sàn ma trận điểm phối cảnh 3D), `liquid_wave.wgsl` (sóng đáy lỏng kép), `vinyl_vu.wgsl` (đĩa than quay & kim VU analog).
2. **GPU Particle & Atmosphere (Compute + Instanced):**
   - Hệ hạt Compute Shader điều khiển bởi trường gió & Bass (Bụi rượu sâm panh, Than hồng nhung, Bụi Sao Tinh Tú, Pháo sáng 4 cánh, Mưa Neon).
   - Lớp khí quyển nhiễu FBM (Sương mù chân trời, Sương mù cực quang, Khói sân khấu, Rò rỉ vàng, Prism Flare, Cảnh trong giấc mơ).
3. **12 Uber-Shader Transitions + Camera Director:**
   - Gom 110+ chuyển tiếp thành 12 Uber-Shader WGSL tham số hóa bằng `assets/presets/transitions.json` (lọc theo: `Tất cả`, `Chia đôi & 3D`, `Động năng`, `Cổ điển`, `Xu hướng`) và áp trực tiếp lên nền visualizer.
   - Hệ thống `Đạo diễn · Máy quay · Thẻ` (rung theo kick, pan/zoom mượt theo Bezier).
4. **Giao diện 3 Tab:**
   - **Tab Nhanh (Đồ họa thiết yếu):** Transform Visualizer (Quy mô %, Độ mờ %, Vị trí X/Y + căn lề nhanh), bật nhanh Khí quyển & Hạt bụi, Tên bài hát/Nghệ sĩ + 6 kiểu bố cục tiêu đề, bảng màu nhấn, thả Ảnh/MP4 nền và thư viện video nền lặp.
   - **Tab Viz (Các thiết lập chính):** Thẻ Master Preset (`Lofi Vibes Màn ảnh rộng`, `Chroma Pulse RGB • Silk Heartline`, `Bass Halo`...) kèm đổi `Màu sắc & Tâm trạng khung cảnh` 1-click, lớp phủ sương mù và khung `Tùy chỉnh nhanh`.
   - **Tab FX:** Nhóm `Clip & FX` (`+ Vòng lặp BG`, `+ Lớp phủ`, `+ Video giới thiệu`, `+ Hiệu ứng chuyển tiếp`), nhóm `Đạo diễn · Máy quay · Thẻ` và lưới 110 hiệu ứng chuyển tiếp có tìm kiếm.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Đổi qua lại giữa ít nhất 3 Master Presets và 4 Mood mỗi preset trong < 16ms.
- [ ] Áp thử 10 transition thuộc các nhóm khác nhau và xuất video MP4 kiểm chứng hoạt động khớp nhịp.
- [ ] Pass `cargo check --workspace`, `cargo test --workspace`, `pnpm --dir apps/desktop typecheck`.