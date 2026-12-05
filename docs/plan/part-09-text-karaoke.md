# Phần 9: Studio Lời bài hát & Karaoke 4K LUX (`text-karaoke`)

## 1. Mục tiêu
Xây dựng bộ máy hiển thị chữ tiếng Việt sắc nét và hiệu ứng Karaoke chất lượng điện ảnh ở độ phân giải 4K.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 5 (`render-engine`), Phần 6 (`video-exporter`).
- **Có thể chạy song song với:** Phần 7, Phần 8.

## 3. Phạm vi triển khai (`crates/text-karaoke`, `assets/shaders`, `apps/desktop`)
1. **Font & Text Shaping (`cosmic-text` + `glyphon`):**
   - Quét toàn bộ font cài sẵn trên Windows qua `fontdb` kèm bộ lọc nhóm font (`Tất cả`, `Sans`, `Serif`, `Display`, `Script`, `Mono`) và hỗ trợ nhập file `.ttf` / `.otf`.
2. **Parser & Trình biên tập LRC/SRT:**
   - Đọc/xuất `.lrc` (hỗ trợ cả mốc theo dòng lẫn enhanced LRC từng từ), `.srt`.
   - Giao diện chỉnh sửa thời gian và chuyển đổi 2 chế độ: `Phụ đề vào/ra` vs `Chế độ Karaoke`.
3. **Per-Glyph Instancing Engine:**
   - Mỗi ký tự tiếng Việt được truyền lên GPU kèm thuộc tính riêng (`char_index`, `in_progress`, `out_progress`, `loop_phase`, `karaoke_fill`, `beat_energy`).
   - Hoạt họa tách biệt 3 pha: `Đi vào (In)` / `Lối ra (Out)` / `Vòng lặp (Loop)` với thanh chỉnh thời lượng (VD: `0.55 giây`) và chế độ đồng bộ `Nhịp từ` (Beat-sync) hoặc `Tốc độ cố định`.
   - Bộ shader chất liệu chữ **4K LUX** (`IMAX Anamorphic`, `Ánh vàng 24K lấp lánh`, `Lăng kính kim cương`, `Rèm nhung`, `Thủy ngân lỏng`, `Đường mòn Spark`, `Khói mượt`...).
4. **Tab Đầu đề (UI):**
   - 6 tab con (`Cử động`, `Lớp phủ`, `Phông chữ`, `Phong cách`, `LRC`, `Thời gian`) và lưới chọn nhanh preset chữ có lọc danh mục (`Tất cả`, `4K sang trọng`).

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Chữ tiếng Việt đủ dấu phức tạp (VD: *"những ánh sáng lấp lánh"*, *"người dệt"*) hiển thị sắc nét, không vỡ nét hay lệch dấu ở độ phân giải 4K.
- [ ] Chạy thử đủ 3 pha In / Out / Loop đồng bộ theo nhịp nhạc và xuất video MP4 chuẩn.
- [ ] Pass `cargo check --workspace`, `cargo test -p text-karaoke`, `pnpm --dir apps/desktop typecheck`.