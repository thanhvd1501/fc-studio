# Phần 7: Giao diện Studio Lõi & Thanh Timeline Canvas 2D (UI Core)

## 1. Mục tiêu
Hoàn thiện bộ khung điều khiển trực quan theo thiết kế Studio và thanh Timeline đa lớp chạy mượt 60fps+ ngay cả khi có hàng chục layer.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 2 (Tauri Shell), Phần 6 (Pipeline Render/Export ổn định).
- **Có thể chạy song song với:** Phần 8, Phần 9.

## 3. Phạm vi triển khai (`apps/desktop/src`)
1. **Top Bar:**
   - 5 tab không gian làm việc: `Nhanh`, `Âm thanh`, `Viz`, `Đầu đề`, `FX`.
   - Bộ chuyển nhanh Master Preset ở giữa (`< #01 - Lofi Vibes >`).
   - Nút bật/tắt bảng `Đạo cụ` (Inspector phải), công tắc EQ, nút Xuất video.
2. **Viewport Control Bar & Status Bar:**
   - Nút đổi nhanh tỷ lệ (`16:9`, `9:16`, `1:1`, `PHÙ HỢP`), độ phân giải (`720p`, `1080p`, `1440p`, `4K`), Undo/Redo, Cài lại, hiển thị `FPS` thực tế.
   - Thanh trạng thái đáy: độ phân giải, số hiệu ứng video, trạng thái Đầu đề, EQ, số Đạo cụ, tên bài hát & thời lượng.
3. **Timeline Đa lớp trên HTML5 Canvas 2D (KHÔNG dùng React state 60fps):**
   - Thanh tab Comp (`Main Comp` + nút `+ Pass`), nút Play/Pause, Jump Start/End, Timecode, Zoom timeline, `+ Thêm lớp`.
   - Cột trái quản lý danh sách Layer: ẩn/hiện (VIS), khóa, đổi `BlendMode` (`CÁCH THỨC`), sắp xếp thứ tự kéo thả, xóa.
   - Vùng Canvas 2D bên phải vẽ thước thời gian, sóng `WaveformPeaks`, kim chạy `playhead_ms` (nhận qua Tauri Binary Channel) và các thanh clip màu cho phép kéo di chuyển hoặc nắm 2 đầu cắt `start_ms..end_ms`.
4. **Tab Âm thanh (Thư viện Âm thanh):**
   - Ô tìm kiếm, nút nạp từ `Suno`, `Mic`, `+ Thêm âm thanh` (kéo thả MP3/WAV/FLAC), danh sách bài hát kèm trạng thái file `.LRC` đính kèm.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Thử nghiệm project có 40 layer clip: kéo zoom và kéo kim scrubbing liên tục giữ UI mượt 60fps+, không giật DOM.
- [ ] Mọi thay đổi trên Timeline đồng bộ tức thì xuống `render-engine`.
- [ ] Pass `pnpm --dir apps/desktop typecheck` và `cargo check --workspace`.