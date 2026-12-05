# Phần 5: Lõi Render Multi-Pass DX12 (`render-engine` Core)

## 1. Mục tiêu
Dựng hệ thống Render Graph 8-Pass dùng chung cho cả Preview và Export, hỗ trợ Pre-comp, hòa trộn phần cứng và Hot-Reload shader WGSL.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 2 (DX12 Surface), Phần 3 (`AudioFrameTable`), Phần 4 (Image & NV12 Video textures).

## 3. Phạm vi triển khai (`crates/render-engine`)
1. **Texture Pool & Ping-Pong `Rgba16Float`:**
   - Mọi bước render trung gian chạy ở 16-bit float tuyến tính để hiệu ứng phát sáng mịn, triệt tiêu vỡ dải màu (*banding*).
2. **Pre-comp DAG Evaluator:**
   - Tự động giải thứ tự vẽ các `Pre-comp` trước vào texture tái sử dụng từ pool, sau đó đưa vào làm đầu vào cho `Main Comp`.
3. **Timeline Culling & Hardware Blend:**
   - Chỉ render layer có `visible == true` và `start_ms <= t <= end_ms`.
   - Ánh xạ `Normal`, `Screen`, `Add`, `Multiply`, `Overlay` vào `wgpu::BlendState`.
4. **Global Uniforms:**
   - Đẩy `MoodPalette`, `TimeUniform`, `AudioSpectrumStorageBuffer` (256 bands + beat metrics) và `TransformUniform` lên GPU một lần mỗi frame.
5. **Các Pass lõi cơ bản:**
   - **Background Pass:** Hỗ trợ RGB tĩnh, NV12 video (chuyển hệ màu BT.709 trong shader) và 3D Depth Parallax.
   - **Post-FX Pass:** Dual Kawase Bloom, Chromatic Aberration, Vignette, Harmonic Color Grading.
   - **Output Pass:** ACES Filmic Tone-Mapping ra sRGB.
6. **Shader Hot-Reload:**
   - Dùng crate `notify` theo dõi `assets/shaders/*.wgsl`, tự biên dịch lại pipeline khi lưu file; nếu sai cú pháp WGSL thì giữ lại shader cũ và báo lỗi dòng lên UI (không crash).

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Render thành công 1 scene mẫu gồm: 1 video nền NV12 + 1 Pre-comp + 1 lớp Blend Screen + Dual Kawase Bloom ở 4K với thời gian GPU frame < 8ms trên GPU tầm trung.
- [ ] Sửa lỗi cú pháp 1 file `.wgsl` đang chạy: app không crash, giữ nguyên hình ảnh cũ và log rõ dòng lỗi.
- [ ] Pass `cargo check --workspace` và `cargo test -p render-engine`.