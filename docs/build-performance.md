# Build Windows: thời gian, cache và kiểm chứng

## Chọn lệnh từ thư mục gốc

Sau khi [cài công cụ và dependencies](../README.md#4-cài-đặt), giữ `ffmpeg.exe` và `ffprobe.exe` trong cùng thư mục trên `PATH`. Trong PowerShell có thể dùng `pnpm.cmd` thay cho `pnpm`.

| Mục tiêu | Lệnh | Phạm vi |
|---|---|---|
| Chỉ TypeScript | `pnpm run typecheck` | Không sinh lại bindings |
| Kiểm tra nhanh | `pnpm run check` | `cargo check --locked --workspace` và TypeScript. Không liên kết, không thay thế test. |
| Phát triển | `pnpm run build:dev` | Sinh bindings, chuẩn bị native, build UI và `target/debug/desktop.exe`; không tạo bộ cài. |
| Phát hành | `pnpm run release:windows` | Sinh bindings, chuẩn bị native, build UI và binary tối ưu, tạo **cả** NSIS và MSI, không tự đăng lên GitHub. |

Nếu thay đổi model/command Rust, chạy `cargo run --locked -p desktop --bin export-bindings` trước khi chỉ chạy `check`. Hai lệnh build đã làm việc này. Không cần chạy tuần tự tất cả các lệnh trong bảng. Với UI, dùng Vite khi đang chỉnh; khi cần kiểm tra đúng hiệu năng GPU/DSP, [build riêng binary release](../README.md#chỉ-build-binary-để-chạy-thử) thay vì so với debug.

## Chẩn đoán trước thay đổi

Thời gian từ API Actions (giây, `main`). Tổng là thời gian cả workflow thành công, không chỉ tổng các cột; còn checkout, thiết lập môi trường, khởi động runner, chuyển job và hoàn tất.

| Run | Tổng | Công cụ + pnpm | Rust → bindings | FFmpeg | Tauri gộp | Upload / tải / phát hành |
|---|---:|---:|---:|---:|---:|---:|
| [#2 · 97348c5](https://github.com/thanhvd1501/fc-studio/actions/runs/49964090771) | 915 | 18 | 390 | 5 | 458 | 5 / 5 / 9 |
| [#4 · 8e42ed8](https://github.com/thanhvd1501/fc-studio/actions/runs/49976798944) | **1326** | 18 | **484** | 6 | **760** | 5 / 7 / 13 |
| [#5 · 3696cce](https://github.com/thanhvd1501/fc-studio/actions/runs/49995408303) | 1537 | 22 | 605 | 5 | 844 | 5 / 12 / 14 |

Ở #4, **20 phút 44 giây trên 22 phút 06 giây (93,8%)** thuộc hai bước: sinh bindings bằng Rust và build/đóng gói. Runner mới chưa khôi phục `target` của lần trước. Không phải toàn bộ Rust build hai lần: trong cùng một job, Cargo tái sử dụng được nhiều dependency; tính năng `custom-protocol` của bản nhúng làm một phần đồ thị khác đi. Bước Tauri cũ gồm cả tải NuGet, chép thư viện và sidecar, `tsc -b`, Vite, Cargo và nén EXE/MSI. Không có số đo tách nhỏ từng phần của 760s từ API. Workflow này không chạy riêng lint, test hay ký chứng thư.

Đo đối chứng trên máy Windows, `3696cce`, hai worker Cargo, **đã có cache cũ**. Không xóa cache để mô phỏng runner mới:

- Trung vị ba lần: `bundle:prepare` 3,18s (đã có hai ZIP), `tsc -b` 2,53s, Vite Windows 2,36s; riêng `pnpm --dir apps/desktop run build` 5,60s. Sáu file native tổng khoảng 498 MB. Hash cả hai bản nguồn/đích của FFmpeg và ffprobe mất 3,86s; không đáng thêm cách bỏ qua copy này.
- `cargo run --locked --release -p desktop --bin export-bindings --timings`: lần đầu 153,00s tính cả khởi động, Cargo 148,8s (679 đơn vị còn mới, 16 cần build). Riêng thư viện `desktop` 74,7s, trong đó codegen 68,3s. Chạy lại không thay đổi: 3,23s.
- Tải cùng gói ONNX 12.458.649 byte và kiểm tra SHA-256: `Invoke-WebRequest` 13,38s / 13,04s, `curl.exe` 0,43s / 0,30s. Không ngoại suy tốc độ đường truyền này cho gói DirectML 202 MB hoặc cho GitHub.

## Thứ tự ưu tiên và giới hạn

1. **Tác động lớn trên CI:** `.github/workflows/release-windows.yml` khôi phục dependency Rust với [rust-cache](https://github.com/Swatinem/rust-cache/tree/d1527c8f67ef9af357290475d4af4b0fab8f12e0) đã ghim commit. Phân tách runner/kiến trúc/profile, theo dõi toolchain, môi trường Cargo, manifest và lockfile. Không cache sản phẩm crate trong workspace hoặc bộ cài; không lưu khi thất bại. Cargo vẫn kiểm tra nguồn và `--locked`. Ví dụ, nếu cache tránh được 50–75% của 484s ở #4, tiết kiệm gộp khoảng **4–6 phút trước chi phí tải/lưu cache**. Đây là kịch bản để kiểm chứng, không phải số đo. Lần đầu có thể chậm hơn vì phải lưu cache.
2. **Script dùng chung:** `apps/desktop/package.json` hạ `opt-level` xuống 0 **chỉ cho package `desktop` khi chạy trình sinh kiểu** bằng [ghi đè cấu hình tạm thời của Cargo](https://doc.rust-lang.org/cargo/reference/profiles.html#overrides). Các dependency giữ profile release. Thử nghiệm: thư viện `desktop` 14,0s thay vì 74,7s (chênh 60,7s); tổng lệnh 25,28s, chỉ 3 đơn vị cần build lại, vì vậy không lấy 153,00 trừ 25,28 làm mức giảm. Trạng thái không đổi 3,26s, gần như không tiết kiệm. `bindings.ts` khớp từng byte. `bundle:compile` chạy lệnh khác, không mang ghi đè sang ứng dụng cuối.
3. **Khi chưa có NuGet:** `apps/desktop/prepare-windows.ps1` ưu tiên `curl.exe` hệ thống qua HTTPS, thử lại khi lỗi tạm thời; nếu không có curl, dùng PowerShell không hiện tiến độ. File tạm chỉ vào `.tools` sau khi khớp SHA-256. Cache hiện có vẫn được kiểm tra. Tiết kiệm khoảng 12,85s cho riêng gói ONNX trong phép đo trên, không cộng mức giảm này vào dự báo CI. Thử tải mới cả hai gói trong thư mục tạm với sidecar giả chỉ để thử copy: 6,34s, cả hai DLL và hai giấy phép khớp bản cũ; gói thử cố ý sai hash bị chặn (mã 1).
4. **Local:** `package.json` tách kiểm tra, debug và release. Bỏ qua nén khi chỉ cần chạy thử, không bỏ qua typecheck hay build lại ứng dụng cho release. Không chạy `bundle:package` riêng trên binary cũ. Các bước CI dùng đúng script con như local để xem riêng thời gian chuẩn bị native, build và đóng gói.
5. **Chưa áp dụng:** không đổi LTO, số codegen unit, `incremental`, tối ưu runtime, chất lượng nén, bộ tài nguyên, chính sách ký/phát hành hay bỏ một trong hai bộ cài. Không chạy hai packager đồng thời vì Tauri vá cùng một file thực thi theo định dạng. Chỉ thử cache `pnpm`/NuGet hoặc thay đổi thuật toán nén ở một thử nghiệm riêng nếu thời gian tiết kiệm vượt chi phí cache và yêu cầu về dung lượng bộ cài.

## Kiểm tra sau thay đổi

Máy Windows, hai worker Cargo, source `3696cce` cộng thay đổi build, cache đã có. Đây là **một lượt local**, không phải thời gian GitHub trước/sau:

| Mốc tính từ lúc bắt đầu `pnpm run release:windows` | Giây | Ghi chú |
|---|---:|---|
| Bắt đầu biên dịch ứng dụng | ~15,7 | Đã sinh bindings với cache, chuẩn bị native, chạy TypeScript và Vite |
| Có `desktop.exe` | 103,1 | Riêng Cargo ~87s, profile `release [optimized]` |
| Xong NSIS | 425,0 | Nén EXE ~320s, 177,49 MiB |
| Xong MSI và thoát thành công | 515,9 | MSI ~91s, 234,88 MiB |

Riêng đóng gói mất khoảng **6 phút 52 giây**, gần 80% lượt này. Đây là phần tránh được nếu chỉ cần binary; debug và release có cache và thời gian biên dịch khác nhau. File bindings không thay đổi; SHA-256 của 84 tài nguyên, DLL, giấy phép đã chuẩn bị và hai sidecar trùng với nguồn tương ứng. Đã đọc bảng file của MSI (88 mục), kiểm tra kích thước chương trình, hai sidecar và hai DLL. Không cài thử, không chạy phát hành từ xa. Workflow qua `actionlint` 1.7.12.

Hai đường chạy local khác đều hoàn tất với mã 0: `pnpm run check` **16,14s** (Rust và TypeScript), `pnpm run build:dev` **116,66s** (tạo binary debug có nhúng frontend, không đóng gói). Binding sinh ở debug và release khớp từng byte. So sánh các thời gian này với nhau chỉ để chọn lệnh phù hợp, không phải mức tăng tốc cho cùng một công việc.

## So sánh đúng cách

- Giữ `target/`, `.tools/`, kho pnpm và phiên bản toolchain ổn định. Không `cargo clean` trong vòng lặp phát triển. Không chia sẻ `target` giữa các checkout hoặc đổi liên tục `RUSTFLAGS`/target triple. Nếu có lỗi checksum, dừng và kiểm tra đúng gói; không tắt xác minh.
- Chạy `Measure-Command { pnpm.cmd run release:windows | Out-Host; if ($LASTEXITCODE) { throw 'Build failed' } }` rồi xem hai báo cáo theo dấu thời gian trong `target/cargo-timings/` (sinh bindings và ứng dụng). So sánh các lần cùng commit, máy và tình trạng cache. Đo ít nhất ba lần để lấy trung vị nếu cần nghiệm thu hiệu năng.
- Trên Actions, so sánh tổng và từng bước kể cả restore/post-save ở lần tạo cache và lần có cache phù hợp. `cold_build` trong Run workflow cho phép bỏ qua cache Rust trên runner mới, **vẫn phát hành khi chạy ở đầu `main`**, không phải dry-run. Không kích hoạt chỉ để đo nếu không muốn đăng release. Khi đổi môi trường có thể đổi `prefix-key` để tách cache thay vì xóa cache máy phát triển.
- Đầu ra: `target/release/bundle/nsis/*-setup.exe` và `target/release/bundle/msi/*.msi`. Trên CI vẫn kiểm tra cả hai, tạo `SHA256SUMS.txt`, chỉ công bố khi đúng commit hiện tại. Trước khi phân phối, [thử cài trên Windows sạch](feature/10-inspector-ai-packaging.md).
