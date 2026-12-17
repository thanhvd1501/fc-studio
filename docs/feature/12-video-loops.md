# Video lặp làm nền và lớp phủ

## Sử dụng

1. Nạp bài hát, vào **Nhanh → Video lặp** hoặc **Inspector → Tài sản → Video lặp**.
2. Chọn **Nền toàn khung** để thay nền tạm thời, hoặc **Lớp phủ** để hòa video lên cảnh. Hai lớp có thể hoạt động cùng lúc.
3. Bấm vào một ảnh thu nhỏ, hoặc **Thêm video từ máy** để chọn MP4, MOV, M4V, MKV, WebM hoặc AVI có luồng hình mà FFmpeg đọc được. Âm thanh của video không trộn vào bài hát.
4. Chọn **Lấp đầy** (cắt giữa, giữ tỉ lệ), **Vừa khung** (giữ trọn ảnh) hoặc **Kéo giãn**. Chỉnh **Tỉ lệ** 10–400% và **Độ mờ** 0–100%. Với lớp phủ có thêm Bình thường / Làm sáng / Cộng / Nhân / Phủ. Mặc định lớp phủ là Làm sáng ở 35%.
5. Trên **Main Comp**, dùng mắt để ẩn/hiện hoặc bấm vào lớp để mở phần chỉnh. Ẩn hay gỡ video nền sẽ khôi phục nền cũ và bản đồ chiều sâu nếu có. Ảnh giữa vẫn độc lập. Gỡ một video khỏi dự án không xóa tệp gốc.

Video dùng chung playhead với nhạc, không phát theo đồng hồ riêng. Khi bài nhạc dài hơn clip, video lặp đến cuối Main Comp. Thay bài hát sẽ cập nhật độ dài với timeline tự bám nhạc; timeline đã có lớp hoặc nội dung định thời không bị tự cắt ngắn. Để xuất đúng thời lượng dự kiến, kiểm tra độ dài Main Comp khi mở dự án cũ.

Các mẫu đi kèm được thiết kế để nối vòng. Ứng dụng không tự chèn crossfade: nếu khung cuối và đầu của video tự nhập khác hẳn nhau thì vẫn sẽ thấy điểm cắt. Muốn nối tự nhiên nên dùng clip có chuyển động tuần hoàn. Tệp tự chọn vẫn ở ngoài dự án; nếu di chuyển tệp hãy chọn lại. Danh sách video gần đây chỉ giữ trong phiên làm việc.

## Cách tích hợp

- Danh mục nằm tại `assets/loops/gallery.json`, mỗi mục có `id`, `name`, `mood`; kèm `<id>.mp4` (H.264, 1280×720, 24 fps, không âm thanh) và `<id>.webp`. Vite chỉ tải ảnh; Tauri đóng gói tài nguyên ở `assets/loops/`. Định danh `builtin-loop://<id>.mp4` được đối chiếu với danh mục trước khi đọc.
- `quickMetadata.loopBackground` và `loopOverlay` là hai trường tùy chọn. Dự án cũ giữ cách hiển thị cũ. Không tạo hàng trăm clip con, không ghi ảnh thu nhỏ hoặc dữ liệu video vào JSON/Undo.
- Preview và export lấy cùng mốc thời gian khung hình, giải mã NV12 theo tốc độ video nguồn. Với CFR có số khung hình xác định, PTS được đánh lại theo số khung để phần đệm âm thanh trong container không gây trôi nhịp. Khi tua xa chỉ giải mã đến pha trong một chu kỳ. VFR giữ timestamp và lấy mẫu trên trục thời gian tuyệt đối, nên tua xa có thể chậm hơn CFR.
- Hai lớp trùng nguồn dùng chung một decoder và texture. Preview đệm trước bốn khung; không khởi động lại FFmpeg khi đến cuối clip. Video nền được vẽ trước ảnh giữa/phổ; overlay ở trên cảnh và dưới các lớp thủ công, chữ. Tỉ lệ dùng kích thước đích thực tế, kể cả màn dọc.
- Kiểm thử: `cargo test -p media-decoder --test video_decode`, `cargo test -p render-engine --lib loop_`, `cargo test -p desktop --lib loop_video` và `cargo test -p video-exporter --test video_loops`. Cần cặp FFmpeg/ffprobe và GPU tương thích cho bài xuất MP4.
