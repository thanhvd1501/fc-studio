# AGENT.md — Hiến Pháp Kỹ Thuật & Quy Tắc Bắt Buộc cho AI Coding Agent

Tài liệu này là **luật bất biến** áp dụng cho mọi phiên làm việc của AI Coding Agent trong dự án **Music Video & Audio Visualizer Studio** (Windows-first Desktop App). Mọi mã nguồn vi phạm bất kỳ điều khoản nào dưới đây đều bị từ chối.

---

## 1. Kiến trúc & Công nghệ Bắt buộc (Non-Negotiable Stack)

- **Nền tảng mục tiêu:** Windows 10/11 (x64) là ưu tiên số 1 (*Windows-first*).
- **Core Engine:** Rust (Edition 2021+, Cargo Workspace).
- **Graphics Engine:** `wgpu` ép buộc backend **`Backends::DX12`** trên Windows; không gian màu trung gian tuyến tính `Rgba16Float` + ACES Filmic Tone-Mapping ra sRGB.
- **Desktop Shell & UI:** Tauri v2 + React 19 + TypeScript (`strict: true`) + Tailwind CSS + Zustand.
- **Hợp đồng dữ liệu (Contract-First):** Toàn bộ struct chia sẻ giữa Rust và TypeScript định nghĩa duy nhất tại `crates/project-schema` với `serde` + `specta` + `tauri-specta`, tự động sinh `apps/desktop/src/types/bindings.ts`. **Cấm viết tay interface TypeScript trùng lặp.**
- **Video Encoding / Decoding:** `ffmpeg.exe` chạy dạng **sidecar** (CLI pipe `stdin`/`stdout`) kết hợp tăng tốc phần cứng Windows (`d3d11va`, `h264_nvenc`, `hevc_nvenc`, `h264_qsv`, `h264_amf`, fallback `libx264`).
- **AI Cục bộ (Windows GPU):** `ort` (ONNX Runtime) + **DirectML Execution Provider** (chạy trên mọi GPU NVIDIA / AMD / Intel mà không cần CUDA Toolkit).

---

## 2. Danh sách CẤM TUYỆT ĐỐI (Hard Prohibitions)

1. **CẤM dùng React state / DOM re-render cho vòng lặp 60fps+:**
   - Tuyệt đối không dùng `React.useState`, `useEffect` hay thao tác DOM để cập nhật: Preview video, kim chạy Timeline (`playhead_ms`), sóng nhạc Waveform, VU meter, hay bộ đếm FPS thời gian thực.
   - Timeline phải vẽ trên **HTML5 Canvas 2D**; Preview phải render trực tiếp bằng **Native `wgpu` DX12** đặt dưới WebView2 trong suốt (`transparent: true`).
2. **CẤM gửi dữ liệu frame hoặc mảng FFT lớn qua Tauri JSON IPC:**
   - Tauri Command (JSON) chỉ dùng cho thao tác rời rạc (đổi preset, sửa text, thêm/xóa layer, bật/tắt EQ).
   - Dữ liệu thời gian thực (chỉ gồm `playhead_ms`, `vu_left`, `vu_right`, `fps`, `export_progress`) phải gửi qua **Tauri Binary Channel** với tần suất $\le 60\text{Hz}$.
3. **CẤM đọc texture RGBA thô ra CPU (`gl.readPixels` / `RGBA8` readback) khi Export:**
   - Bắt buộc dùng **WGSL Compute Shader** chuyển `Rgba16Float -> NV12 (BT.709)` trực tiếp trên GPU, kết hợp **Triple-Buffered Async Readback** (`MAP_READ` ring-buffer 3 slot) đẩy thẳng vào `stdin` của `ffmpeg.exe`.
4. **CẤM biên dịch C-FFI `ffmpeg-next` trên Windows:**
   - Không thêm `ffmpeg-next`, `ffmpeg-sys` hay bất kỳ crate C-binding FFmpeg nào vào `Cargo.toml`.
5. **CẤM tạo hàng trăm file shader chuyển tiếp rời rạc:**
   - 110+ hiệu ứng chuyển tiếp phải gom thành **12 Uber-Shader WGSL** tham số hóa hoàn toàn bằng dữ liệu JSON (`assets/presets/transitions.json`).
6. **CẤM cấp phát bộ nhớ (heap allocation) hoặc lock trong Audio Callback:**
   - Callback của `cpal` (WASAPI) chỉ được giao tiếp qua **lock-free ring buffer** (`ringbuf`). Cấm `Vec::push`, `Mutex::lock`, `format!`, hay ghi log I/O trong audio thread.
7. **CẤM `unwrap()` / `expect()` trên dữ liệu người dùng hoặc Shader Hot-Reload:**
   - Lỗi đọc file, lỗi LRC/SRT, lỗi cú pháp WGSL phải trả về `Result<T, AppError>`. Khi sửa file `.wgsl` bị lỗi cú pháp, phải giữ nguyên pipeline cũ và báo rõ dòng lỗi lên UI, tuyệt đối không crash app.

---

## 3. Cấu trúc Monorepo & Ranh giới Phụ thuộc

```text
/
├── AGENT.md                    # Hiến pháp kỹ thuật (file này)
├── docs/plans/                 # Kế hoạch chi tiết từng Phần (part-01 ... part-10)
├── Cargo.toml                  # Cargo Workspace root
├── assets/
│   ├── shaders/                # WGSL shaders (hỗ trợ hot-reload qua crate notify)
│   └── presets/                # JSON presets (Master, Moods, Transitions, 4K LUX)
├── crates/
│   ├── project-schema/         # Single source of truth (structs + specta + CommandStack)
│   ├── audio-engine/           # symphonia + rubato + cpal WASAPI + Biquad EQ + rustfft
│   ├── media-decoder/          # Image cache + NV12 video decoder (Preview & Export)
│   ├── text-karaoke/           # cosmic-text + glyphon + LRC/SRT parser + Per-Glyph engine
│   ├── render-engine/          # wgpu DX12 8-Pass Render Graph + Texture Pool + Hot-reload
│   ├── script-runtime/         # Rhai expression engine + WGSL validator
│   ├── video-exporter/         # Headless DX12 + NV12 Compute + Triple-buffer + FFmpeg sidecar
│   └── ai-pipeline/            # ort + DirectML (Depth Anything V2, Stem Separation)
└── apps/
    └── desktop/                # Tauri v2 (src-tauri + React 19 + Tailwind + Zustand)
```

### Luật phụ thuộc giữa các crate (Dependency Rules)
- `project-schema`: **0 phụ thuộc nội bộ**.
- `audio-engine`, `media-decoder`, `text-karaoke`, `script-runtime`, `ai-pipeline`: chỉ được phụ thuộc `project-schema`.
- `render-engine`: phụ thuộc `project-schema`, `audio-engine`, `media-decoder`, `text-karaoke`.
- `video-exporter`: phụ thuộc `project-schema`, `render-engine` (headless mode), `audio-engine` (`AudioFrameTable` deterministic).
- Cấm phụ thuộc vòng tròn (circular dependency) dưới mọi hình thức.

---

## 4. Nguyên tắc Xác định (Determinism) giữa Preview & Export

- Mọi dữ liệu phân tích âm thanh (`AudioFrameTable`) phải được tính trước (*pre-compute*) theo mốc khung hình chuẩn để tại cùng một `frame_index`, dữ liệu FFT/RMS/Beat trả ra **giống nhau 100%** giữa Preview và Export.
- Khi Export, bước nhảy thời gian bắt buộc cố định theo công thức:
  $$t = \frac{\text{frame}}{\text{fps}}$$
- Không dùng đồng hồ hệ thống (`std::time::Instant`) để tính toán hiệu ứng bên trong Render Graph; mọi hiệu ứng phải phụ thuộc duy nhất vào `TimeUniform` truyền từ bên ngoài.

---

## 5. Quy trình Thực thi Bắt buộc cho AI Agent (3 Bước)

Khi được giao triển khai một Phần (`docs/plans/part-XX-*.md`):

1. **Đọc đúng phạm vi:** Chỉ đọc `AGENT.md`, file `docs/plans/part-XX-*.md` hiện tại và các file liên quan từ phần trước. Không tự ý sửa code ngoài phạm vi phần đang làm.
2. **Chốt Design ngắn trước khi viết code:** Liệt kê rõ:
   - Danh sách file sẽ tạo mới / chỉnh sửa.
   - Các struct, trait, public API chính.
   - Xác nhận tuân thủ Mục 2 (Danh sách CẤM).
3. **Kỷ luật Nghiệm thu (Quality Gate):** Một Phần **chỉ được phép kết thúc** khi tất cả unit test cho tiêu chí nghiệm thu đã viết xong và 3 lệnh sau pass sạch không có lỗi nghiêm trọng:
   ```bash
   cargo check --workspace
   cargo test --workspace
   pnpm --dir apps/desktop typecheck
   ```