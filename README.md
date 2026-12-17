# FC Studio — Music Visualizer Studio

Ứng dụng desktop để dựng music video và hình ảnh chuyển động theo âm thanh, ưu tiên **Windows 10/11 x64**. Dự án kết hợp giao diện React trong Tauri với engine Rust và preview GPU native qua DirectX 12.

**[Tải bản Windows x64 mới nhất](https://github.com/thanhvd1501/fc-studio/releases/latest)** · [Bộ cài EXE](https://github.com/thanhvd1501/fc-studio/releases/latest/download/FC-Studio-Windows-x64-setup.exe) · [Bộ cài MSI](https://github.com/thanhvd1501/fc-studio/releases/latest/download/FC-Studio-Windows-x64.msi)

Chỉ cần cài **một** trong hai bản. Bộ cài đã kèm FFmpeg, ffprobe, ONNX Runtime, DirectML và tài nguyên của ứng dụng. Các liên kết tải sẽ hoạt động sau lần phát hành thành công đầu tiên. Xem [lịch sử phát hành](https://github.com/thanhvd1501/fc-studio/releases) để tải bản cũ.

## 1. Tổng quan

Các thành phần đã có trong mã nguồn:

- Workspace chỉnh sửa composition, layer, palette, hiệu ứng và thông tin bài hát.
- Timeline Canvas: waveform, scrub, di chuyển/cắt clip, zoom, undo/redo.
- Nạp âm thanh MP3/WAV/FLAC từ file hoặc nguồn URL được hỗ trợ; thu microphone; playback, EQ và phân tích FFT/RMS/beat.
- Preview native bằng `wgpu`/DX12, render graph HDR, compositing, post-FX và hot-reload shader WGSL.
- Cache ảnh, decode video qua FFmpeg/ffprobe với đường tăng tốc phần cứng và fallback phần mềm.
- Hàng đợi export MP4, chọn độ phân giải, tỉ lệ khung hình, FPS và audio; hỗ trợ encoder GPU nếu khả dụng và fallback H.264 `libx264`.
- Project JSON có phần mở rộng `.mvproj`; Rust sinh kiểu dữ liệu và command wrapper TypeScript để đồng bộ frontend/backend.

**Phạm vi hiện tại:** `text-karaoke`, `script-runtime` và `ai-pipeline` mới là các crate khung. Karaoke theo từng glyph, script Rhai và suy luận ONNX/DirectML chưa được triển khai trong những crate này. Các điều khiển tiêu đề trong UI chưa đồng nghĩa với engine karaoke hoàn chỉnh. ProRes chưa được exporter hỗ trợ.

### Công nghệ

| Thành phần | Công nghệ |
| --- | --- |
| Desktop shell | Tauri 2, WebView2 |
| UI | React 19, TypeScript, Vite 7, Tailwind CSS 4, Zustand 5 |
| Engine | Rust edition 2021, Cargo workspace |
| GPU | wgpu 24, WGSL, DX12 trên Windows |
| Audio | Symphonia, Rubato, CPAL/WASAPI, RustFFT, ringbuf |
| Media và export | FFmpeg + ffprobe chạy dưới dạng tiến trình CLI |
| Contract Rust/TypeScript | Serde, Specta, tauri-specta |

Preview chạy trong renderer native bên dưới WebView trong suốt. Dữ liệu realtime như playhead/VU/FPS đi qua binary channel; thao tác chỉnh sửa dùng Tauri command. Dữ liệu frame và FFT không được truyền qua JSON IPC.

## 2. Cấu trúc repository

```text
fc-studio/
├── apps/desktop/
│   ├── src/                 # React UI, timeline, store và bindings được sinh
│   ├── src-tauri/           # Tauri app, command, renderer và export queue
│   └── tests/               # Playwright kiểm tra timeline/UI
├── crates/
│   ├── project-schema/      # Model project, validation, history, kiểu chia sẻ
│   ├── audio-engine/        # Decode, resample, playback, capture, EQ, FFT
│   ├── media-decoder/       # Cache ảnh và decode video/NV12
│   ├── render-engine/       # Render graph, compositing, shader hot-reload
│   ├── video-exporter/      # Render headless, GPU → NV12 → FFmpeg
│   ├── text-karaoke/        # Khung module text/karaoke
│   ├── script-runtime/      # Khung module scripting
│   └── ai-pipeline/         # Khung module AI cục bộ
├── assets/shaders/          # WGSL dùng chung cho preview và export
├── docs/feature/            # Mô tả các phần đã triển khai và cách kiểm tra
├── docs/plans/              # Kế hoạch từng giai đoạn
├── docs/scripts/            # Script đo/kiểm tra media decoder
├── AGENT.md                 # Quy tắc kiến trúc và phát triển
├── Cargo.toml              # Rust workspace
└── pnpm-workspace.yaml     # Frontend workspace
```

## 3. Yêu cầu môi trường

Hướng dẫn sử dụng **PowerShell trên Windows**, chạy tại thư mục gốc repository trừ khi có ghi chú khác.

| Công cụ | Yêu cầu |
| --- | --- |
| Windows | Windows 10/11 x64, GPU và driver hỗ trợ DirectX 12 |
| Git | Để clone repository |
| Node.js | `20.19+` thuộc nhánh 20, hoặc `22.12+` (yêu cầu của Vite 7) |
| pnpm | **10.0.0**, theo `packageManager` trong `package.json` |
| Rust | Stable cập nhật, toolchain `x86_64-pc-windows-msvc`; repository chưa pin phiên bản Rust |
| C++ build tools | Visual Studio Build Tools 2022, workload **Desktop development with C++**, MSVC x64/x86 và Windows SDK |
| WebView2 | Microsoft Edge WebView2 Evergreen Runtime để chạy Tauri |
| FFmpeg | Cặp `ffmpeg.exe` và `ffprobe.exe` cùng thư mục, cần cho decode video và export |
| Microsoft Edge | Cần nếu chạy bộ test Playwright hiện tại (`channel: msedge`) |

Lần build Rust đầu tiên cần tải dependencies và có thể mất nhiều thời gian. Native preview hiện chỉ được khởi động trên Windows; các nền tảng khác chưa có quy trình chạy desktop tương đương được tài liệu hóa ở đây.

## 4. Cài đặt

### Bước 1: Clone mã nguồn

```powershell
git clone https://github.com/thanhvd1501/fc-studio.git
cd fc-studio
```

Nếu đã có repository, mở PowerShell tại thư mục đó.

### Bước 2: Chuẩn bị Rust và pnpm

Cài Node.js, Git, Rust qua rustup, C++ build tools và WebView2 theo bảng yêu cầu ở trên. Mở terminal mới sau khi cài để nhận cập nhật `PATH`.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc
rustup default stable-x86_64-pc-windows-msvc
npm install --global pnpm@10.0.0
```

Kiểm tra công cụ:

```powershell
git --version
node --version
pnpm --version
rustc --version
cargo --version
rustup show active-toolchain
```

### Bước 3: Cài dependencies frontend

```powershell
pnpm install --frozen-lockfile
```

Cargo tự tải dependencies Rust khi chạy các lệnh `cargo check`, `cargo run` hoặc `cargo build`. Không cần cài FFmpeg SDK hay biên dịch FFmpeg C bindings.

### Bước 4: Cấu hình FFmpeg và ffprobe

Chuẩn bị bản FFmpeg cho Windows có cả `ffmpeg.exe`, `ffprobe.exe` và encoder `libx264`. Có thể đặt hai file vào thư mục phát triển đã được gitignore:

```text
fc-studio/
└── .tools/ffmpeg/
    ├── ffmpeg.exe
    └── ffprobe.exe
```

Đặt đường dẫn rõ ràng trong PowerShell dùng để chạy app:

```powershell
$env:FC_STUDIO_FFMPEG = (Resolve-Path .\.tools\ffmpeg\ffmpeg.exe).Path
& $env:FC_STUDIO_FFMPEG -version
& .\.tools\ffmpeg\ffprobe.exe -version
& $env:FC_STUDIO_FFMPEG -encoders
```

Biến này trỏ tới **file executable**, không phải thư mục. `ffprobe.exe` bắt buộc nằm cạnh `ffmpeg.exe`. Biến `$env:...` chỉ áp dụng cho terminal hiện tại và các tiến trình con; đặt lại nếu mở terminal khác.

Nếu FFmpeg đã được cài sẵn, thay giá trị bằng đường dẫn tuyệt đối, ví dụ:

```powershell
$env:FC_STUDIO_FFMPEG = 'C:\Tools\ffmpeg\bin\ffmpeg.exe'
```

Ngoài biến này, app còn tìm cạnh executable, trong các thư mục sidecar, thư mục phát triển và `PATH`. Dùng biến đường dẫn tuyệt đối giúp tránh khác biệt về thư mục làm việc khi chạy qua các công cụ khác nhau. Khi đóng gói trên máy, script `prepare-windows.ps1` tìm `ffmpeg.exe` qua `PATH` và lấy `ffprobe.exe` trong cùng thư mục. Không cần file `.env` hay API key để chạy luồng desktop hiện tại.

## 5. Chạy dự án ở chế độ phát triển

Mở **hai terminal**, đều tại thư mục gốc repository.

**Terminal 1 — chạy frontend:**

```powershell
pnpm --dir apps/desktop dev
```

Giữ terminal chạy. Vite phục vụ tại `http://127.0.0.1:1420`, dùng cổng cố định; nếu cổng bận thì lệnh sẽ báo lỗi.

**Terminal 2 — chạy ứng dụng desktop:**

```powershell
$env:FC_STUDIO_FFMPEG = (Resolve-Path .\.tools\ffmpeg\ffmpeg.exe).Path
cargo run -p desktop --bin desktop
```

Nếu dùng FFmpeg ở nơi khác, thay dòng gán biến theo bước cài đặt. Cửa sổ **Music Visualizer Studio** sẽ mở khi biên dịch xong. Cách chạy trực tiếp bằng Cargo không tự thực thi `beforeDevCommand`, nên cần giữ Vite hoạt động ở terminal 1.

Frontend hỗ trợ cập nhật khi sửa file qua Vite. Sau khi sửa Rust, dừng và chạy lại lệnh Cargo. Shader WGSL có cơ chế hot-reload riêng; shader không hợp lệ sẽ giữ pipeline hợp lệ trước đó và báo lỗi.

Để dừng: đóng cửa sổ desktop và nhấn `Ctrl+C` ở terminal Vite; có thể dùng `Ctrl+C` tại terminal Cargo khi cần.

### Chỉ xem UI trên trình duyệt

Chạy `pnpm --dir apps/desktop dev`, sau đó mở [giao diện local](http://127.0.0.1:1420). Chế độ này phục vụ kiểm tra layout/UI, không khởi động renderer DX12 hay các command Rust cho audio, mic và export. Một số panel sẽ hiển thị `Connecting editor…` vì chưa kết nối native backend.

Repository hiện không khai báo script `pnpm dev` ở thư mục gốc hoặc script `pnpm tauri`; dùng các lệnh có `--dir apps/desktop` và Cargo như trên.

## 6. Thao tác thử sau khi mở app

1. Chọn tab **Âm thanh**, kéo thả MP3/WAV/FLAC vào cửa sổ hoặc nhập đường dẫn tuyệt đối rồi chọn **+ Thêm âm thanh / Suno**. Nên thử file local trước.
2. Chọn **Viz → + Visualizer** để thêm layer phản ứng theo âm thanh; chọn palette trong **Master Preset**.
3. Dùng `Space` để play/pause; `Home` về đầu, `End` tới cuối. Có thể scrub, kéo clip và trim tại timeline.
4. Dùng `Ctrl+Z` để undo, `Ctrl+Shift+Z` để redo. Tab **FX** bật/tắt các render pass; các panel có thể kéo đổi kích thước.
5. Chọn **Export**, nhập **Output MP4 path** tuyệt đối trong thư mục có quyền ghi, chỉnh resolution/aspect/FPS/audio rồi chọn **Add to queue**. Dialog lấy project editor hiện tại khi mở; cũng có thể nhập đường dẫn `.mvproj` và chọn **Load project**. Theo dõi trạng thái hoặc chọn **Cancel** để hủy.

Thu âm bằng **Mic** cần thiết bị input mặc định và quyền microphone của Windows; chọn **Stop recording** để kết thúc. Mỗi lần thu bị giới hạn tối đa 10 phút.

## 7. Build và phát hành bản Windows x64

| Mục đích | Lệnh từ gốc repo |
|---|---|
| Kiểm tra Rust và TypeScript, không đóng gói | `pnpm run check` |
| Build thử với frontend nhúng, không tạo bộ cài | `pnpm run build:dev` |
| Release tối ưu, tạo cả EXE và MSI | `pnpm run release:windows` |

Hai lệnh build tự sinh lại bindings và cần FFmpeg/ffprobe trên `PATH`. Nếu chỉ sửa giao diện, dùng Vite như mục 5. Xem [số đo, cách so sánh cache và lưu ý về build](docs/build-performance.md).

### Tự động trên GitHub

Mỗi lần push lên `main`, [workflow Windows release](.github/workflows/release-windows.yml) tự build hai bộ cài và đăng lên [GitHub Releases](https://github.com/thanhvd1501/fc-studio/releases/latest). Không cần tạo tag thủ công. Khi có nhiều lần push liên tiếp, chỉ bản còn ở đầu nhánh `main` mới được phát hành.

- Xem tiến độ hoặc chạy lại trên `main` tại [Actions → Windows release](https://github.com/thanhvd1501/fc-studio/actions/workflows/release-windows.yml).
- Mỗi bản có tag `windows-<số lần chạy>.<lần thử>`, hai bộ cài và `SHA256SUMS.txt`. Đối chiếu mã kiểm tra bằng `Get-FileHash .\FC-Studio-Windows-x64-setup.exe -Algorithm SHA256`.
- GitHub Actions phải được bật. Chỉ bước phát hành cần quyền `contents: write` của `GITHUB_TOKEN` do GitHub cấp; không cần thêm token cá nhân.

### Tạo bộ cài trên máy

Sau khi cài dependencies ở mục 4, đảm bảo `ffmpeg.exe` và `ffprobe.exe` nằm trong cùng một thư mục trên `PATH`. Nếu dùng thư mục `.tools/ffmpeg/` ở trên:

```powershell
$env:Path = "$PWD\.tools\ffmpeg;$env:Path"
pnpm run release:windows
```

Lệnh trên cập nhật kiểu TypeScript từ Rust, chuẩn bị thư viện native, build frontend, biên dịch ứng dụng ở profile release rồi đóng gói bằng Tauri. Kết quả nằm tại `target/release/bundle/nsis/` (EXE) và `target/release/bundle/msi/` (MSI). Chạy local không đăng bản phát hành lên GitHub.

### Chỉ build binary để chạy thử

Dùng `pnpm run build:dev` để tạo `target/debug/desktop.exe`. Nếu cần đúng binary **release** (không tạo bộ cài), chạy lần lượt ba bước dưới đây và dừng nếu có lỗi:

```powershell
pnpm --dir apps/desktop run bindings:release
pnpm --dir apps/desktop run bundle:prepare
pnpm --dir apps/desktop run bundle:compile
```

Kết quả:

- Frontend: `apps/desktop/dist/`.
- Ứng dụng: `target/release/desktop.exe` (khi không ghi đè target hoặc thư mục output của Cargo).

Chạy bản release:

```powershell
$env:FC_STUDIO_FFMPEG = (Resolve-Path .\.tools\ffmpeg\ffmpeg.exe).Path
& .\target\release\desktop.exe
```

Bản này dùng frontend đã build nên không cần chạy Vite. Đây là binary release, chưa phải bộ cài MSI/NSIS. Nếu chuyển sang máy khác, cần WebView2 và cặp FFmpeg/ffprobe; có thể đặt hai executable media cạnh `desktop.exe`. Việc phân phối FFmpeg cần tuân theo giấy phép của bản FFmpeg được chọn.

## 8. Kiểm tra và phát triển

Các lệnh kiểm tra chính, chạy tại thư mục gốc:

```powershell
cargo check --workspace
cargo test --workspace
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop build
```

Root có alias `pnpm typecheck` tương đương lệnh typecheck phía trên.

Kiểm tra timeline/UI với Playwright:

```powershell
pnpm --dir apps/desktop test:timeline
```

Cấu hình hiện dùng **Microsoft Edge cài trên máy**, chạy headless và tự bật Vite nếu chưa có server tại cổng 1420. Test này đo hành vi Canvas/UI trong trình duyệt, không xác nhận preview DX12, chất lượng audio hay microphone. Một số test Rust phụ thuộc GPU/FFmpeg có thể skip nếu môi trường thiếu thành phần; các test hardware gắn `#[ignore]` cần chạy riêng theo [tài liệu tính năng](docs/feature/).

Sau khi thay đổi model hoặc command Rust dùng chung, sinh lại bindings rồi typecheck:

```powershell
cargo run -p desktop --bin export-bindings
pnpm --dir apps/desktop typecheck
```

Không sửa tay `apps/desktop/src/types/bindings.ts`. App debug cũng tự sinh lại file khi khởi động.

## 9. Xử lý lỗi thường gặp

| Hiện tượng | Cách xử lý |
| --- | --- |
| Không tìm thấy `pnpm`, `cargo` hoặc `rustc` | Kiểm tra cài đặt và `PATH`, mở terminal mới, chạy lại các lệnh kiểm tra phiên bản. |
| `link.exe`/Windows SDK không có hoặc lỗi linker MSVC | Bổ sung workload Desktop development with C++, MSVC và Windows SDK; kiểm tra toolchain đang dùng đuôi `windows-msvc`. |
| App không mở được WebView | Cài/khôi phục WebView2 Evergreen Runtime. |
| Không kết nối được `127.0.0.1:1420` | Chạy Vite ở terminal 1 trước; giữ terminal đó hoạt động. |
| Cổng 1420 đang được sử dụng | Dừng Vite cũ hoặc tiến trình đang chiếm cổng. Nếu đổi cổng, cập nhật đồng bộ Vite, Tauri `devUrl` và cấu hình/test Playwright. |
| `ffmpeg_not_found` hoặc thiếu companion ffprobe | Kiểm tra `FC_STUDIO_FFMPEG` trỏ tới file tồn tại và `ffprobe.exe` nằm cùng thư mục; đặt biến trong terminal chạy Cargo. |
| Encoder phần cứng không khả dụng | Kiểm tra driver và danh sách `ffmpeg -encoders`; bản FFmpeg cần có `libx264` để fallback. |
| Preview DX12 lỗi hoặc không hiển thị | Chạy trên Windows với GPU/driver DX12 phù hợp; xem lỗi trên UI và terminal Cargo. Chạy bằng trình duyệt không tạo native preview. |
| Microphone báo lỗi/không thu được | Kiểm tra input mặc định và quyền cho desktop apps truy cập microphone trong Windows Settings. |
| Playwright không tìm thấy Edge | Cài Microsoft Edge; bộ test đang chọn `msedge`, không dùng Chromium mặc định. |

## 10. Tài liệu liên quan

- [Quy tắc kiến trúc và phát triển](AGENT.md).
- [Các tính năng đã triển khai](docs/feature/).
- [Kế hoạch triển khai](docs/plans/).
- [UI core và timeline](docs/feature/07-ui-core-timeline.md).
- [Media decoder và FFmpeg sidecar](docs/feature/04-media-decoder.md).
- [Render engine](docs/feature/05-render-engine-core.md).
- [Video exporter](docs/feature/06-video-exporter.md).
