# Ảnh nền và ảnh giữa

Trong tab **Nhanh**, phần **Ảnh nền & ảnh giữa** có hai vùng độc lập:

- **Nền toàn khung**: chọn PNG/JPEG/WebP bằng hộp thoại Windows, dán đường dẫn ảnh/video rồi bấm **Áp dụng nền lớn**, hoặc kéo ảnh/video vào cửa sổ. Ảnh mới phủ kín khung và crop giữa, không kéo giãn. Những dự án cũ không có trường `backgroundCover` vẫn giữ cách hiển thị trước đây; video tiếp tục dùng chế độ nền lặp.
- **Ảnh giữa**: chọn hoặc dán đường dẫn ảnh khác. Chọn **Vuông**, **Vuông bo góc** hoặc **Tròn**. Ảnh phủ kín mặt nạ. Hai nút **Gỡ** chỉ tác động đến vùng tương ứng. Có thể chọn hình trước khi chọn ảnh.
- **Kích thước ảnh giữa**: sau khi chọn ảnh, kéo thanh trượt từ 10% đến 100% cạnh ngắn của khung. Với hình tròn, con số này là đường kính. **Đặt lại** trả về 58%, cũng là kích thước của dự án cũ. Thay ảnh hoặc đổi hình dạng vẫn giữ kích thước. Mỗi lần kéo là một bước Undo, không thay đổi nền lớn hay tỷ lệ sóng.
- **Ảnh có sẵn**: trước tiên chọn **Dùng làm nền lớn** hoặc **Dùng làm ảnh giữa**, rồi chọn một trong 18 ảnh. Danh sách dùng chung giữa giao diện và bộ giải mã ở `assets/backgrounds/gallery.txt`.

### Năm preset có nền riêng

Trong **Viz → Master Presets**, chọn **Synthwave Highway** (mặt trời và hai dãy cột phổ), **Crystal Forest** (vòng tinh thể), **Neon Monoliths** (hai phía xanh và đỏ), **Volcanic Resonance** (cổng sóng cùng đèn quét trên hai đỉnh núi) hoặc **Celestial Islands** (cổng sáng giữa mây). Phổ và tia sáng do bộ dựng hình vẽ theo nhạc, không phải một phần của tệp ảnh. Ở ba cảnh xa lộ, rừng và núi lửa, **Đèn sân khấu** bật/tắt chùm tia gắn với cảnh.

Nếu chưa có nền lớn, mỗi preset trên tự đặt nền tương ứng. Chỉ nền tự đặt (`quickMetadata.presetBackground`) đi theo preset và được gỡ khi chuyển sang preset không kèm ảnh. Nền chọn bằng tay, video và ảnh giữa vẫn giữ nguyên. Muốn dùng nền đi kèm thay cho nền tự chọn, hãy **Gỡ nền lớn** rồi chọn lại preset trong **Viz**.

Hai ảnh, hình dạng và kích thước (`centerImage.sizePercent`) lưu cùng `quickMetadata`, dùng Undo/Redo của editor. Ảnh lựa chọn từ thư viện nội bộ lưu định danh `builtin-scene://…` và tải từ bộ asset ứng dụng khi xem/xuất. Các ảnh tự chọn vẫn là tệp bên ngoài; nếu di chuyển dự án, giữ lại ảnh nguồn hoặc cập nhật lại đường dẫn.

Ảnh lớn và ảnh giữa ghép trong cùng pass Background của renderer native, dưới visualizer, hạt, media overlay và tiêu đề. Bản xem trước và xuất video dùng cùng phép crop và mặt nạ; camera/transition của scene tiếp tục áp dụng cho nhóm nền. Bản xem thử trong trình duyệt chỉ minh họa bố cục ảnh web và bộ ảnh có sẵn; hộp thoại chọn tệp và hiển thị tệp cục bộ thuộc bản Windows.

Kiểm tra: `cargo test -p project-schema --test project_schema`, `cargo test -p render-engine --test scene`, `cargo test -p video-exporter --test scene_images` và `apps/desktop/tests/scene-images.spec.js`.

