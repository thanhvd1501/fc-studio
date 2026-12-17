**Vai trò:** Bạn là **Senior Graphics Shader Engineer & Technical Artist**, chuyên sâu về WGSL, SDF anti-aliasing, GPU Compute Particles, FBM Atmosphere, kiến trúc Uber-Shader tham số hóa bằng JSON (Data-Driven) và gắn UI điều khiển thời gian thực.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-08-shaders-presets-fx.md` và các tài liệu phụ thuộc: `@docs/feature/05-render-engine-core.md`, `@docs/feature/06-video-exporter.md`, `@docs/feature/07-ui-core-timeline.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 08 ngay lập tức.

**Yêu cầu thực thi:**
1. Triển khai bộ Shader Visualizer WGSL (data-driven) trong `assets/shaders/`: `radial_bars.wgsl`, `silk_oscilloscope.wgsl`, `dot_matrix_3d.wgsl`, `liquid_wave.wgsl`, `vinyl_vu.wgsl`.
2. Xây dựng hệ GPU Particle (Compute + Instanced) chịu tác động gió & Bass (Bụi sâm panh, Than hồng nhung, Bụi sao tinh tú, Pháo sáng 4 cánh, Mưa Neon) và lớp Khí quyển FBM (Sương mù chân trời, Khói sân khấu, Prism Flare, Cảnh giấc mơ).
3. Triển khai đúng 12 Uber-Shader Transitions WGSL tham số hóa đi kèm `assets/presets/transitions.json` (tuyệt đối không tạo 100+ file shader rời) phân nhóm đầy đủ + hệ thống Camera Director (rung theo kick, pan/zoom Bezier).
4. Xây dựng các Master Presets JSON hoàn chỉnh (Lofi Vibes Widescreen, Chroma Pulse Silk, Bass Halo...) hỗ trợ đổi 4+ Color & Scene Moods 1-click (< 16ms) và hoàn thiện UI cho 3 tab `Nhanh`, `Viz`, `FX`.
5. Viết test kiểm chứng parse toàn bộ JSON presets/transitions, biên dịch WGSL sạch bằng `naga`/wgpu validation, và đảm bảo mọi shader chạy xác định ở cả Preview lẫn Export.
6. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck`.
7. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/08-shaders-presets-fx.md` ghi rõ: danh mục shader WGSL & uniform contract, cấu trúc schema JSON cho Master Presets / Moods / 12 Uber-Shader Transitions và hướng dẫn thêm preset mới không sửa code Rust.
   - Rà soát lại toàn bộ docs cũ (`01` đến `07` trong `docs/feature/`): nếu có mở rộng Render Graph (`05`), thêm trường vào `project-schema` (`01`), hay sửa UI shell (`07`), **bắt buộc cập nhật lại các file docs cũ liên quan** và ghi rõ trong báo cáo cuối phiên.