# Phần 10 · Inspector, AI cục bộ và bộ cài Windows

## Inspector và lịch sử

`Inspector.tsx` dùng hợp đồng sinh từ `project-schema`. Sau khi đổi kiểu Rust, chạy `cargo run -p desktop --bin export-bindings`.

| Tab | Thao tác |
| --- | --- |
| Phòng thu | Chọn một trong bảy gói của `studio.json`. Editor chép SceneFx từ master, thay hạt và khí quyển. Shader chạy ở độ phân giải đầu ra, kể cả 4K. |
| Các lớp | Chọn lớp, sửa thời gian, opacity, hòa trộn và các trường sinh từ transform. Nguồn chỉ hiện với ảnh, video hoặc pre-comp. Khóa lớp để ngăn sửa. |
| Tài sản | Đặt nền, lớp phủ hoặc intro. Chọn ảnh cục bộ để tạo chiều sâu. Nạp track trước khi tách stem. |
| Nhà xây dựng | Đặt kích thước composition, căn chỉnh visualizer, chỉnh hạt và khí quyển, thêm hoặc đưa lớp lên trên. Cấu hình Export độc lập. |

Zustand gửi tuần tự qua `editor_commit`. Rust giữ 100 bước trong `CommandStack`. Ctrl+Z và Ctrl+Shift+Z dùng cùng lịch sử với nút Undo/Redo. Ô nhập giữ phím tắt của trình duyệt. Kéo timeline gửi bản nháp qua `editor_update`, nhả con trỏ mới tạo bước lịch sử. Trình duyệt thử nghiệm dùng lịch sử bộ nhớ.

Mỗi lần sửa, undo hoặc redo, ứng dụng đồng bộ file tạm rồi thay `%LOCALAPPDATA%\com.musicvisualizer.studio\autosave.mvproj`. **Chọn Tài sản → Khôi phục trước khi sửa phiên mới** vì chỉ có một bản tự lưu. Nhật ký undo không ghi vào JSON.

## AudioBinding và script

Mỗi lớp có tối đa 32 liên kết. Chọn `band` (0–255), `drums`, `bass` hoặc `vocals`. Attack và release tính bằng ms từ 0 đến 2000. `audio_engine::automation::envelope` dựng lại đường bao trong cửa sổ sáu hằng số thời gian tại mốc frame. Preview và export đều gọi `render_engine::graph::plan_frame`.

1. Lấy mức tín hiệu và làm mượt. Rhai nhận `signal`, `beat` (onset) và `time` (giây). Thử `signal * 0.7 + beat * 0.3`.
2. Chặn kết quả trong [0, 1], ánh xạ sang [min, max] rồi nội suy từ giá trị gốc theo amount. Với dự án cũ thiếu signal, cộng amount nhân giá trị đã ánh xạ vào giá trị gốc.
3. Áp dụng lên opacity, x, y, rotation (độ), scale hoặc height. Thiếu tín hiệu cho đầu vào 0. Biểu thức lỗi bị bỏ qua ở frame đó.

Desktop đăng ký Rhai qua `graph::EXPRESSION`. Mỗi luồng lưu tối đa 128 AST. Chỉ biên dịch biểu thức số dài tối đa 512 byte, giới hạn độ sâu 24 và 256 thao tác. Tắt module, định nghĩa hàm, đối tượng, chỉ mục, vòng lặp, eval và xuất log. Không đăng ký API tệp hay mạng.

Editor kiểm tra WGSL sau 450 ms. Naga ghép globals và fullscreen trước thân layer, báo dòng trong module và vị trí bắt đầu thân shader. Điểm vào fragment là `fs_main`. GPU chỉ thay pipeline khi biên dịch thành công. Dự án lưu thân WGSL chung cho mọi lớp. Lỗi GPU hiện qua `viewport-renderer-error`. Chỉ dùng WGSL tin cậy vì hạn mức Rhai không áp dụng cho GPU.

## ONNX Runtime và DirectML

`analyze_media` chạy trên worker. Model lưu trong `%LOCALAPPDATA%\com.musicvisualizer.studio\models`. Danh sách tại `crates/ai-pipeline/src/lib.rs` khóa revision và SHA-256. Mỗi lần dùng đều kiểm tra checksum. Nếu thiếu hoặc sai, tải HTTPS vào file tạm tối đa 128 MiB rồi xác minh trước khi thay cache. `ai-progress` mang tên, số byte hoặc frame và tổng số. Lần đầu cần kết nối Hugging Face và CDN của kho.

| Model | Cache | Kết quả |
| --- | --- | --- |
| [Depth Anything V2 Small](https://huggingface.co/onnx-community/depth-anything-v2-small) | depth-v2-small.onnx | RGB 518 × 518 chuẩn hóa ImageNet. PNG độ sâu tương đối dùng làm texture phụ của Background::Parallax. |
| [Open-Unmix HQ Drums](https://huggingface.co/MixDirective/open-unmix-umxhq-drums-onnx) | drums.onnx | Trống, bao gồm kick |
| [Open-Unmix HQ Bass](https://huggingface.co/MixDirective/open-unmix-umxhq-bass-onnx) | bass.onnx | Bass |
| [Open-Unmix HQ Vocals](https://huggingface.co/MixDirective/open-unmix-umxhq-vocals-onnx) | vocals.onnx | Giọng hát |

ORT nạp DLL cạnh EXE, đăng ký DirectML, tắt thực thi song song và memory pattern. Đăng ký provider thất bại sẽ trả lỗi. Thời gian suy luận tùy GPU và driver.

PCM stereo 48 kHz được lấy mẫu lại ở 44,1 kHz, STFT Hann 4096, hop 1024. Mỗi model dự đoán phổ biên độ từng nguồn theo đoạn 384 frame, có tối đa 64 frame ngữ cảnh mỗi bên. Ứng dụng lưu năng lượng chuẩn hóa của ba stem trong tệp `.umx` (UMX1, ba f32 little-endian mỗi frame) cho AudioBinding. Không xuất ba WAV. `KaraokeSync::align` là điểm mở rộng cho căn lời theo vocal. PNG và UMX nằm cùng thư mục cache. Khi chuyển máy cần mang theo các tệp này và cập nhật đường dẫn hoặc phân tích lại.

## Build Windows 11 x64

Máy build cần Rust MSVC x64, Visual Studio C++ Build Tools, Windows SDK, Node, pnpm, WebView2 và ffmpeg.exe cùng ffprobe.exe trong một thư mục trên PATH. Từ gốc repo chạy trong PowerShell.

```powershell
pnpm.cmd install --frozen-lockfile
pnpm.cmd run check
cargo test --locked --workspace
pnpm.cmd --dir apps/desktop exec playwright test inspector.spec.js
pnpm.cmd run build:dev        # Chạy thử, không tạo bộ cài
pnpm.cmd run release:windows  # Phát hành, không cần chạy build:dev trước
```

`prepare-windows.ps1` tải NuGet Microsoft.ML.OnnxRuntime.DirectML 1.24.4 và Microsoft.AI.DirectML 1.15.4, xác minh SHA-256 và lấy DLL x64 cùng giấy phép. Script chuẩn bị hai sidecar mang hậu tố target triple. Kiểm tra quyền phân phối và tài liệu giấy phép của bản FFmpeg đã chọn trước khi phát hành.

Hai lệnh bundle hợp nhất `src-tauri/release.json` với `tauri.conf.json`. Dùng các script này để có đủ sidecar và DLL. Dry-run dùng `tauri build --debug --no-bundle`. Bản release tạo `target/release/bundle/nsis/*.exe` và `target/release/bundle/msi/*.msi`. Thư mục shader, preset và tài nguyên runtime đi kèm bộ cài. Model ONNX nằm ngoài cây đóng gói.

### Nghiệm thu

Ví dụ sau dùng ảnh và sóng thử, lưu kết quả trong `.tools/model-smoke`.

```powershell
New-Item -ItemType Directory -Force target/debug/examples
Copy-Item apps/desktop/src-tauri/binaries/*.dll target/debug/examples
cargo run -p ai-pipeline --example smoke -- --provider-only
cargo run -p ai-pipeline --example smoke
cargo test -p desktop --lib inspector_batch -- --ignored
```

Kiểm thử `inspector_batch` xếp hai bản xuất 400 ms có chữ tiếng Việt và shader lớp vào hàng đợi native. Kiểm thử xác minh thứ tự hoàn tất và kích thước bằng ffprobe.

Trên Windows 11 sạch có driver DX12, thử riêng từng trình cài. Kiểm tra ffmpeg, ffprobe, hai DLL và assets cạnh chương trình. Tạo depth từ ảnh, tách ba stem, liên kết Vocal với scale, nhập karaoke, thử lỗi WGSL rồi undo và khôi phục sau khi mở lại. Xếp hai job 3840 × 2160 và 1080 × 1920 với tên đầu ra khác nhau. Xác minh cả hai video, âm thanh và đồng bộ chữ bằng ffprobe và phát lại. Dry-run không chứng minh các bước nghiệm thu này.

## Kết quả kiểm tra tại máy phát triển

Đã chạy đồ thị ReLU nhỏ qua phiên ONNX Runtime đăng ký DirectML. Hai video thử 400 ms qua hàng đợi có kích thước 3840 × 2160 và 1080 × 1920 theo ffprobe. Bốn checksum khớp metadata của các revision đã ghim. CDN ngắt kết nối khi tải trọng số, nên chưa xác nhận chất lượng ảnh chiều sâu, độ tách stem hay mục tiêu 0,5–1 giây. Chưa cài thử NSIS hoặc MSI trên Windows sạch.
