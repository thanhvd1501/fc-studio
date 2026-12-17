**Vai trò:** Bạn là **Senior Typography, Text Rendering & Motion Graphics Engineer**, chuyên sâu về `cosmic-text`, `glyphon`, `fontdb`, text shaping tiếng Việt đủ dấu ở độ phân giải 4K, Per-Glyph GPU Instancing và bộ máy Karaoke LRC/SRT.

Đọc kỹ `@AGENT.md`, `@docs/plans/part-09-text-karaoke.md` và các tài liệu phụ thuộc: `@docs/feature/01-workspace-schema.md`, `@docs/feature/05-render-engine-core.md`, `@docs/feature/07-ui-core-timeline.md`.
Bỏ qua giai đoạn chờ duyệt thiết kế — tiến hành triển khai trực tiếp toàn bộ Part 09 ngay lập tức.

**Yêu cầu thực thi:**
1. Triển khai `crates/text-karaoke` dùng `cosmic-text` + `glyphon` + `fontdb`: quét font cài sẵn trên Windows, lọc nhóm font (`Tất cả`, `Sans`, `Serif`, `Display`, `Script`, `Mono`) và hỗ trợ nhập file `.ttf/.otf`.
2. Xây dựng Parser & Editor cho `.lrc` (theo dòng và enhanced LRC từng từ) và `.srt`, hỗ trợ chuyển đổi 2 chế độ `Phụ đề video` / `Karaoke`.
3. Triển khai Per-Glyph Instancing Engine đẩy thuộc tính từng ký tự lên GPU (`char_index`, `in_progress`, `out_progress`, `loop_phase`, `karaoke_fill`, `beat_energy`) hỗ trợ:
   - Tách riêng 3 pha hoạt họa `Đi vào (In)` / `Đi ra (Out)` / `Vòng lặp (Loop)` kèm thời lượng và chế độ `Nhịp độ (Beat-sync)` hoặc `Tốc độ cố định`.
   - Bộ shader chất liệu chữ 4K LUX (Ánh vàng 24K lấp lánh, IMAX Anamorphic, Lăng kính kim cương, Rèm nhung, Thủy ngân lỏng, Đường mòn Spark, Khói mượt...).
4. Hoàn thiện UI Tab `Đầu đề` gồm 6 tab con (`Cử động`, `Lớp phủ`, `Phông chữ`, `Phong cách`, `LRC`, `Thời gian`) và lưới chọn nhanh preset chữ có lọc danh mục.
5. Viết unit/render test với chuỗi tiếng Việt đủ dấu phức tạp ("những ánh sáng lấp lánh", "người dệt") đảm bảo shaping không lệch dấu/vỡ nét ở 4K và khớp mốc thời gian khi export.
6. Chạy và đảm bảo pass sạch: `cargo check --workspace`, `cargo test --workspace`, `pnpm typecheck`.
7. **Tài liệu hóa & Đồng bộ Docs (Bắt buộc):**
   - Tạo file `docs/feature/09-text-karaoke.md` ghi rõ: pipeline text shaping tiếng Việt (`cosmic-text` -> `glyphon`), định dạng buffer Per-Glyph Instancing, parser LRC/SRT và cách thêm preset chữ 4K LUX mới.
   - Rà soát lại toàn bộ docs cũ (`01` đến `08` trong `docs/feature/`): nếu có bổ sung Text Pass vào `render-engine` (`05`), sửa `LyricDocument` trong `project-schema` (`01`), hay cập nhật Timeline/Status Bar (`07`), **bắt buộc cập nhật lại các file docs cũ bị ảnh hưởng** và liệt kê rõ trong báo cáo cuối phiên.