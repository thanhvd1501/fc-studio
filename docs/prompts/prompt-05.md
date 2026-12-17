**Vai trò:** Bạn là **Principal Real-time Graphics & Render Graph Engineer**, chuyên sâu về `wgpu` DirectX 12, kiến trúc Multi-Pass Render Graph HDR (`Rgba16Float`), Pre-comp DAG, Post-FX (Dual Kawase Bloom, ACES Tone-Mapping) và WGSL Shader Hot-Reload.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-05-render-engine-core.md` và các tài liệu phụ thuộc: `@docs/feature/01-workspace-schema.md`, `@docs/feature/02-tauri-wgpu-viewport.md`, `@docs/feature/03-audio-engine.md`, `@docs/feature/04-media-decoder.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 05 ngay lập tức.

**Yêu cầu thực thi:**
1. Triển khai Render Graph 8-Pass trong `crates/render-engine` dùng chung cho cả Preview và Export, sử dụng Texture Pool ping-pong định dạng `Rgba16Float`.
2. Xây dựng Pre-comp DAG Evaluator, Timeline Culling (`visible && start_ms <= t <= end_ms`), ánh xạ phần cứng `wgpu::BlendState` (`Normal`, `Screen`, `Add`, `Multiply`, `Overlay`), và hệ thống Global Uniforms (`MoodPalette`, `TimeUniform`, `AudioSpectrumStorageBuffer`, `TransformUniform`).
3. Hoàn thiện các pass lõi: Background Pass (ảnh RGB, video NV12, 3D Depth Parallax), Post-FX Pass (Dual Kawase Bloom, Chromatic Aberration, Vignette, Harmonic Color Grading) và ACES Filmic Tone-Mapping ra sRGB.
4. Tích hợp WGSL Shader Hot-Reload dùng crate `notify` theo dõi `assets/shaders/*.wgsl`: biên dịch lại nóng khi lưu file, giữ pipeline cũ và trả lỗi dòng về UI nếu cú pháp WGSL sai (không crash app).
5. Viết test render scene mẫu (video NV12 + Pre-comp + Blend Screen + Dual Kawase Bloom) và test hot-reload lỗi cú pháp an toàn.
6. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck`.
7. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/05-render-engine-core.md` ghi rõ: sơ đồ 8-Pass Render Graph, layout Global Uniforms/BindGroups cho shader viết về sau, quy ước Pre-comp DAG và cơ chế Hot-Reload WGSL.
   - Rà soát lại toàn bộ docs cũ (`01` đến `04` trong `docs/feature/`): nếu quá trình tích hợp có sửa đổi API/code của Viewport (`02`), Audio (`03`), Media Decoder (`04`) hoặc `project-schema` (`01`), **bắt buộc cập nhật lại các file docs cũ bị ảnh hưởng** và liệt kê cụ thể trong báo cáo cuối phiên.