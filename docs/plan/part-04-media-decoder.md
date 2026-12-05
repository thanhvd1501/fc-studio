# Phần 4: Bộ giải mã Ảnh, Video nền lặp & Overlay (`media-decoder`)

## 1. Mục tiêu
Nạp ảnh tĩnh, Logo và giải mã video nền lặp (MP4/WebM) hoặc video intro/overlay bằng phần cứng mà không làm nghẽn CPU hay tràn RAM.

## 2. Phụ thuộc & Đầu vào
- **Phụ thuộc:** Phần 1 (`project-schema`).
- **Có thể chạy song song với:** Phần 2, Phần 3.

## 3. Phạm vi triển khai (`crates/media-decoder`)
1. **Image Asset Manager:**
   - Nạp PNG/JPG/WebP bất đồng bộ, quản lý cache texture GPU kèm cơ chế giải phóng khi xóa layer.
   - Hỗ trợ tải ảnh/video từ URL trực tiếp.
2. **Video Stream Decoder (NV12):**
   - Giải mã video qua `ffmpeg.exe` sidecar (ưu tiên hardware decode `d3d11va` trên Windows) xuất frame dạng **NV12** (mặt phẳng Y `R8Unorm` + mặt phẳng UV `Rg8Unorm`) vào ring-buffer 4 frame.
   - Tuyệt đối không dùng C-FFI `ffmpeg-next`.
3. **2 chế độ vận hành:**
   - **Chế độ Preview:** Giải mã bất đồng bộ theo `playhead_ms`, hỗ trợ tự lặp liền mạch (*seamless loop*) cho video nền.
   - **Chế độ Export:** Seek và trả về chính xác khung hình ứng với mốc $t = \frac{\text{frame}}{\text{fps}}$, không bỏ sót frame.

## 4. Tiêu chí nghiệm thu & Lệnh kiểm chứng
- [ ] Chạy đồng thời 2 luồng video 1080p60 (nền lặp + overlay) với CPU < 15% và RAM ổn định không tăng theo thời gian.
- [ ] Kiểm thử chế độ Export trả về đúng số lượng frame theo công thức $\text{duration} \times \text{fps}$.
- [ ] Pass `cargo check --workspace` và `cargo test -p media-decoder`.