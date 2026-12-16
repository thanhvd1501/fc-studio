# Ảnh nền và ảnh giữa

Trong tab **Nhanh**, phần **Ảnh nền & ảnh giữa** có hai vùng độc lập:

- **Nền toàn khung**: chọn PNG/JPEG/WebP bằng hộp thoại Windows, dán đường dẫn ảnh/video rồi bấm **Áp dụng nền lớn**, hoặc kéo ảnh/video vào cửa sổ. Ảnh mới phủ kín khung và crop giữa, không kéo giãn. Những dự án cũ không có trường `backgroundCover` vẫn giữ cách hiển thị trước đây; video tiếp tục dùng chế độ nền lặp.
- **Ảnh giữa**: chọn hoặc dán đường dẫn ảnh khác. Chọn **Vuông**, **Vuông bo góc** hoặc **Tròn**. Ảnh phủ kín mặt nạ, rộng 58% cạnh ngắn theo tỷ lệ của composition. Hai nút **Gỡ** chỉ tác động đến vùng tương ứng. Có thể chọn hình trước khi chọn ảnh.
- **Ảnh có sẵn**: trước tiên chọn **Dùng làm nền lớn** hoặc **Dùng làm ảnh giữa**, rồi chọn Aurora Lake, Neon Ridges hoặc Velvet Orbit. Mỗi ảnh dùng được ở cả hai vị trí.

Hai ảnh và hình dạng lưu cùng `quickMetadata`, dùng Undo/Redo của editor. Ảnh lựa chọn từ thư viện nội bộ lưu định danh `builtin-scene://…` và tải từ bộ asset ứng dụng khi xem/xuất. Các ảnh tự chọn vẫn là tệp bên ngoài; nếu di chuyển dự án, giữ lại ảnh nguồn hoặc cập nhật lại đường dẫn.

Ảnh lớn và ảnh giữa ghép trong cùng pass Background của renderer native, dưới visualizer, hạt, media overlay và tiêu đề. Bản xem trước và xuất video dùng cùng phép crop và mặt nạ; camera/transition của scene tiếp tục áp dụng cho nhóm nền. Bản xem thử trong trình duyệt chỉ minh họa bố cục ảnh web và bộ ảnh có sẵn; hộp thoại chọn tệp và hiển thị tệp cục bộ thuộc bản Windows.

Kiểm tra: `cargo test -p project-schema --test project_schema`, `cargo test -p render-engine --test scene`, `cargo test -p video-exporter --test scene_images` và `apps/desktop/tests/scene-images.spec.js`.

