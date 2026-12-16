# Part 08 · Shader, preset và FX

## Luồng render

Preview và Export gọi cùng `plan_frame`. Sau lượt nền, `Scene` đọc nền và vẽ visualizer cùng khí quyển vào texture HDR còn lại. Nếu bật hạt, compute tạo 512 instance rồi một lượt draw cộng ánh sáng vào cảnh. `Director` lấy mẫu cảnh này trước khi composite các layer timeline, bloom và tone mapping. Vì thế camera và transition tác động lên nền visualizer, còn overlay và tiêu đề có hệ tọa độ riêng.

Thời gian shader lấy từ frame index và fps. Trường hạt tính vị trí trực tiếp từ seed, thời gian, bass và gió. Silk tái tạo vệt lụa bằng bảy mẫu lệch pha với biên độ từ phổ hiện tại. Hai cách này cho phép tua ngược hoặc bắt đầu export từ một frame mà không cần chạy bù các frame trước.

## Danh mục WGSL

| Module trong `assets/shaders/` | Hình ảnh và tín hiệu |
| --- | --- |
| `radial_bars.wgsl` | 128–144 thanh hướng tâm lấy mẫu phổ theo góc và vòng sáng theo bass |
| `silk_oscilloscope.wgsl` | Đường lụa SDF, độ rộng biên theo đạo hàm pixel, vệt gradient |
| `dot_matrix_3d.wgsl` | Lưới chấm phối cảnh, bán kính theo năng lượng từng dải tần |
| `liquid_wave.wgsl` | Hai lớp sóng đáy lệch pha và viền sáng |
| `vinyl_vu.wgsl` | Rãnh vinyl, phản sáng quay và kim VU theo RMS |
| `pulse_visualizers.wgsl` | Hai dạng ECG, gai hướng tâm, sóng đối xứng và vòng quỹ đạo; dùng phổ và xung beat |
| `atmosphere.wgsl` | FBM bốn octave với sáu kiểu mặt nạ và màu |
| `scene.wgsl` | Chọn visualizer, đặt vị trí và trộn khí quyển vào HDR |
| `particles.wgsl` | Compute `simulate`, vertex `sprite`, fragment `shade`. Năm kiểu gồm bụi sâm panh, than hồng, bụi sao, pháo sáng và mưa neon |
| `transition_{family}.wgsl` | 12 hàm lấy mẫu theo họ được liệt kê dưới đây |
| `director.wgsl` | Đường cong Bézier bậc ba với bốn giá trị điều khiển 0, 0, 1, 1 cho pan/zoom, rung theo onset và bass, chọn hàm transition |

## Uniform contract

Scene và Director tái sử dụng ABI Part 05. Group 0 chứa time/palette ở binding 0 và 256 band cùng sáu chỉ số âm thanh ở binding 1. Group 1 chứa bốn vec4 của draw ở binding 0, texture cảnh nguồn ở binding 1 và sampler ở binding 4. Màu trong shader là RGB tuyến tính.

| Pass | `options` | `transform` | `effects` |
| --- | --- | --- | --- |
| Scene | visualizer từ 0 theo bảng ánh xạ Rust, số dải phổ, khí quyển từ 1 hoặc 0 để tắt, reserved | offset UV X/Y, scale, opacity | xung đã làm mượt, kick, reserved, reserved |
| Director | family từ 1 hoặc 0 để tắt, tiến độ clip, góc radian, tần số | tiến độ composition, pan, zoom, kick | intensity ở X |

Particle compute dùng layout riêng. Group 0 binding 0 là ba vec4 (48 byte) chứa `[seconds,bass,wind,species]`, `[primary RGB,aspect]`, `[accent RGBA]`. Binding 1 là storage read-write. Mỗi instance chiếm 32 byte, gồm tâm XY và nửa kích thước XY theo NDC, rồi RGB và species. Vertex đọc chính buffer này với step mode Instance. Mỗi workgroup có 64 invocation và mỗi instance vẽ sáu đỉnh.

## Catalog JSON

Các catalog trong `assets/presets/` là mảng JSON. Desktop bundle đóng gói chúng khi build. Khi người dùng chọn, editor ghi bản sao tham số đã giải quyết vào project và tạo một mục undo. Export có thể dựng lại project ngay cả sau khi catalog được đổi tên.

- `masters.json` chứa `name`, danh sách tên `moods` và `scene` theo kiểu Rust `SceneFx`. `scene.preset` là ID duy nhất. Các lựa chọn `visualizer` gồm `radialBars`, `silkOscilloscope`, `dotMatrix3d`, `liquidWave`, `vinylVu`, `ecgRing`, `ecgLine`, `radialSpikes`, `dualMirrorWave`, `orbitPulseRing`.
- `particles` nhận `champagne`, `embers`, `stardust`, `flares`, `neonRain` hoặc null. `atmosphere` nhận `horizon`, `aurora`, `smoke`, `gold`, `prism`, `dream` hoặc null.
- `position` có hai số theo đơn vị UV. Mỗi tọa độ, `wind`, `kick`, `pan`, `zoom` thuộc [−1,1]. `scale` thuộc [0.05,4], `opacity` thuộc [0,1] và `bars` là số nguyên 128–144.
- `moods.json` dùng `MoodPalette` với tên duy nhất và sáu màu sRGB dạng `#RRGGBB` cho `background`, `primary`, `secondary`, `accent`, `text`, `glow`. Mood đầu tiên là mặc định của master.
- `transitions.json` chứa 120 mẫu. Mỗi mẫu có `id`, `name`, `group`, `durationMs`, `intensity` trong [0,1] và `style` gồm `family`, `angle` tính bằng radian, `frequency` trong [1,64]. Khi bấm mẫu, FX chèn clip tại playhead. Cường độ tăng rồi giảm theo nửa chu kỳ sin. Khoảng hoạt động là [startMs,endMs). Nếu clip chồng nhau, clip được chèn sau có ưu tiên.

| Nhóm | Family |
| --- | --- |
| Chia đôi & 3D | split, cube, shutter |
| Động năng | zoom, whirl, slide |
| Cổ điển | fade, iris, wipe |
| Xu hướng | glitch, ripple, prism |

## Thêm preset

1. Sao chép một phần tử trong `masters.json`, đặt ID và tên mới, chọn visualizer, hạt, khí quyển và thông số camera.
2. Chọn ít nhất bốn tên mood hiện có. Để tạo mood mới, thêm một palette vào `moods.json` rồi tham chiếu tên đó.
3. Để thêm một transition, sao chép phần tử cùng họ trong `transitions.json`, đặt ID duy nhất và chỉnh tham số. Ví dụ dưới đây tạo dải prism hẹp trong 600 ms.

```json
{"id":"prism-fine-violet","name":"Prism · Violet","group":"Xu hướng","durationMs":600,"intensity":0.7,"style":{"family":"prism","angle":0.785,"frequency":18}}
```

4. Chạy `cargo test -p project-schema --test scene_catalog` và build lại desktop. Các tab tự đọc thêm phần tử từ catalog.

## Kiểm chứng

- `cargo test -p render-engine --test scene` kiểm tra Naga, pipeline GPU và giữ pipeline cũ nếu hot-reload lỗi.
- `cargo test -p video-exporter` so sánh byte NV12 sau khi Preview tua ngược với Export dựng trực tiếp cùng frame cho cả 12 họ. Bài MP4 ngắn xuất 720p30, kiểm tra 60 frame, mốc xung âm thanh và thời lượng mux.
- `pnpm --dir apps/desktop exec playwright test` bấm mọi master và bốn mood cho mỗi master, đo thao tác chọn đến lúc editor cập nhật, rồi kiểm tra tìm kiếm, chèn và undo. Phép đo browser không bao gồm độ trễ IPC, GPU và trình bày lên màn hình.

Ngày 11/12/2026, Playwright trên Edge đo tối đa 9,3 ms cho 40 thao tác chọn master và mood. Test DX12 cho cùng kết quả NV12 ở cả 12 họ transition sau khi tua. Bản MP4 720p30 dài hai giây có 60 frame, với đỉnh âm thanh của từng xung nằm trong một frame so với tâm clip tương ứng.

## Preset ECG và pulse

Circular ECG / Pulse Ring chạy hình P–QRS–T quanh vòng sáng; Linear ECG / Horizon Pulse chạy cùng hình xung ngang với vệt sáng tắt dần. Cả hai có bốn xung cao thấp xen kẽ với khoảng cách lệch, đỉnh nhọn, hõm sâu và một nhịp nảy phụ nhỏ; bass, onset và phổ tăng cường chúng mà không làm mất khác biệt giữa các đỉnh. Radial Spikes có gai thuôn theo từng dải phổ, Dual Mirror Wave có hai đường sóng đối xứng, Orbit Pulse Ring gồm ba quỹ đạo có pha riêng. Mỗi master dùng bốn palette có sẵn; vị trí, tỷ lệ, độ mờ và số dải phổ chỉnh trong Nhanh hoặc Viz; pan, zoom và kick trong FX. Gió tiếp tục điều khiển lớp hạt đã chọn.

Cả preview và xuất video dùng cùng shader Scene và bảng audio đã phân tích. Xung bắt ngay vào onset rồi giảm theo hàm mũ 115 ms, về 0 sau 460 ms, không tích lũy theo số frame đã phát. Có thể tua hoặc xuất đoạn mà không cần chạy bù. Kick điều chỉnh biên độ xung và vẫn giữ điều khiển camera hiện có; glow được vẽ cộng có giới hạn trước khi vẽ media overlay và tiêu đề.

## Neon Crown, Prism HUD và đèn sân khấu

Trong **Viz → Master Presets**, chọn **Neon Crown** để xem tám cụm gai phổ hướng vào và ra khỏi vòng sáng. **Prism HUD** có thang cung đứt đoạn, các đỉnh xung và hai dải sóng mảnh đan nhau. Cả hai dùng Midnight Neon mặc định; đổi mood để thay bảng màu mà không đổi ảnh nền. Nếu có ảnh giữa, vòng tự giãn ra để chừa chỗ cho ảnh.

**Đèn sân khấu** trong Viz hoặc Nhanh bật/tắt riêng các chùm tia quét chéo từ hai bên. Đèn dùng cùng nhịp đã làm mượt, không phụ thuộc vào khí quyển hoặc độ mờ của sóng. Có thể bật đèn trên ECG và các master khác. Hai master mới đặt `stageLights: true`; dự án cũ không có trường này mặc định tắt.

## Part 09 integration

Text materials live in assets/presets/text.json and one text_lux.wgsl shader. Their native instanced pass runs after scene/director/layers and before bloom, so text glow participates in HDR post-FX. The Spike Halo master uses the distinct ID spike-halo and the supported radialBars visualizer with 144 bars. See [Part 09](09-text-karaoke.md).

## Part 10 integration

`studio.json` ánh xạ bảy gói trong Phòng thu tới chỉ số trong `masters.json`, khí quyển và hạt. Khi sắp xếp lại master, cập nhật các chỉ số này. Editor chép `SceneFx` vào dự án. WGSL trong Các lớp chỉ thay thân `layer.wgsl` và dùng lại `globals.wgsl` cùng `fullscreen.wgsl`. Mã được lưu trong `Project.layerShader`. See [Part 10](10-inspector-ai-packaging.md).
