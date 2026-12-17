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
| `modern_atmospheres.wgsl` | Tám hiệu ứng khí quyển theo bảng màu, thời gian và gió. Không cần thêm texture hay lượt render |
| `scene.wgsl` | Chọn visualizer, đặt vị trí và trộn khí quyển vào HDR |
| `particles.wgsl` | Compute `simulate`, vertex `sprite`, fragment `shade`. Năm kiểu gồm bụi sâm panh, than hồng, bụi sao, pháo sáng và mưa neon |
| `transition_{family}.wgsl` | 12 hàm lấy mẫu theo họ được liệt kê dưới đây |
| `director.wgsl` | Đường cong Bézier bậc ba với bốn giá trị điều khiển 0, 0, 1, 1 cho pan/zoom, rung theo onset và bass, chọn hàm transition |

## Uniform contract

Scene và Director tái sử dụng ABI Part 05. Group 0 chứa time/palette ở binding 0 và 256 band cùng sáu chỉ số âm thanh ở binding 1. Group 1 chứa bốn vec4 của draw ở binding 0, texture cảnh nguồn ở binding 1 và sampler ở binding 4. Màu trong shader là RGB tuyến tính.

| Pass | `options` | `transform` | `effects` |
| --- | --- | --- | --- |
| Scene | visualizer từ 0 theo bảng ánh xạ Rust, số dải phổ, khí quyển từ 1 hoặc 0 để tắt, đèn sân khấu | offset UV X/Y, scale, opacity | xung đã làm mượt, kick, dạng ảnh giữa, tỷ lệ khung hình |
| Director | family từ 1 hoặc 0 để tắt, tiến độ clip, góc radian, tần số | tiến độ composition, pan, zoom, kick | intensity ở X |

Particle compute dùng layout riêng. Group 0 binding 0 là ba vec4 (48 byte) chứa `[seconds,bass,wind,species]`, `[primary RGB,aspect]`, `[accent RGBA]`. Binding 1 là storage read-write. Mỗi instance chiếm 32 byte, gồm tâm XY và nửa kích thước XY theo NDC, rồi RGB và species. Vertex đọc chính buffer này với step mode Instance. Mỗi workgroup có 64 invocation và mỗi instance vẽ sáu đỉnh.

## Catalog JSON

Các catalog trong `assets/presets/` là mảng JSON. Desktop bundle đóng gói chúng khi build. Khi người dùng chọn, editor ghi bản sao tham số đã giải quyết vào project và tạo một mục undo. Export có thể dựng lại project ngay cả sau khi catalog được đổi tên.

- `masters.json` chứa `name`, danh sách tên `moods` và `scene` theo kiểu Rust `SceneFx`. `scene.preset` là ID duy nhất. Các lựa chọn `visualizer` gồm `radialBars`, `silkOscilloscope`, `dotMatrix3d`, `liquidWave`, `vinylVu`, `ecgRing`, `ecgLine`, `radialSpikes`, `dualMirrorWave`, `orbitPulseRing`.
- `particles` nhận `champagne`, `embers`, `stardust`, `flares`, `neonRain` hoặc null. `atmosphere` giữ sáu lựa chọn cũ (`horizon`, `aurora`, `smoke`, `gold`, `prism`, `dream`), bổ sung `silkCurtain`, `sunShafts`, `lunarHalo`, `lensBokeh`, `nebula`, `waterCaustics`, `velvetDunes`, `anamorphicFlare`; null để tắt.
- `position` có hai số theo đơn vị UV. Mỗi tọa độ, `wind`, `kick`, `pan`, `zoom` thuộc [−1,1]. `scale` thuộc [0.05,4], `opacity` thuộc [0,1] và `bars` là số nguyên 128–144.
- `moods.json` dùng `MoodPalette` với tên duy nhất và sáu màu sRGB dạng `#RRGGBB` cho `background`, `primary`, `secondary`, `accent`, `text`, `glow`. Mood đầu tiên **trong danh sách của từng master** là mặc định của master đó.
- **Viz → Màu sắc & tâm trạng khung cảnh** có 19 bảng màu cho mỗi master. Dải màu trên mỗi nút hiển thị lần lượt `primary`, `secondary`, `accent`. Chọn bảng màu không đổi ảnh nền hoặc thông số hiệu ứng đang dùng. Chỉnh từng màu ở tab **Nhanh** nếu cần.
- `transitions.json` chứa 120 mẫu. Mỗi mẫu có `id`, `name`, `group`, `durationMs`, `intensity` trong [0,1] và `style` gồm `family`, `angle` tính bằng radian, `frequency` trong [1,64]. Khi bấm mẫu, FX chèn clip tại playhead. Cường độ tăng rồi giảm theo nửa chu kỳ sin. Khoảng hoạt động là [startMs,endMs). Nếu clip chồng nhau, clip được chèn sau có ưu tiên.

| Nhóm | Family |
| --- | --- |
| Chia đôi & 3D | split, cube, shutter |
| Động năng | zoom, whirl, slide |
| Cổ điển | fade, iris, wipe |
| Xu hướng | glitch, ripple, prism |

## Thêm preset

Ảnh trong **Viz → Master Presets** là khung hình tĩnh của từng preset với mood mặc định, nền đi kèm (nếu có) và cùng một mẫu nhịp. Khi đổi preset, shader hoặc màu mặc định, chạy `cargo run --locked -p render-engine --example master_previews` trên máy có GPU, rồi đưa các tệp `assets/master-previews/<scene.preset>.webp` vào Git. Vite đóng gói các ảnh cục bộ; ứng dụng không dựng thêm cảnh trong lúc duyệt.

1. Sao chép một phần tử trong `masters.json`, đặt ID và tên mới, chọn visualizer, hạt, khí quyển và thông số camera.
2. Liệt kê đủ các mood của `moods.json` một lần trong mỗi master, ưu tiên mood mặc định ở đầu. Khi thêm mood mới, nối tên vào cuối danh sách của từng master để giữ nguyên thứ tự cũ rồi cập nhật số lượng mong đợi trong các bài kiểm thử.
3. Để thêm một transition, sao chép phần tử cùng họ trong `transitions.json`, đặt ID duy nhất và chỉnh tham số. Ví dụ dưới đây tạo dải prism hẹp trong 600 ms.

```json
{"id":"prism-fine-violet","name":"Prism · Violet","group":"Xu hướng","durationMs":600,"intensity":0.7,"style":{"family":"prism","angle":0.785,"frequency":18}}
```

4. Chạy `cargo test -p project-schema --test scene_catalog` và build lại desktop. Các tab tự đọc thêm phần tử từ catalog.

## Kiểm chứng

- `cargo test -p render-engine --test scene` kiểm tra Naga, pipeline GPU và giữ pipeline cũ nếu hot-reload lỗi.
- `cargo test -p video-exporter` so sánh byte NV12 sau khi Preview tua ngược với Export dựng trực tiếp cùng frame cho cả 12 họ. Bài MP4 ngắn xuất 720p30, kiểm tra 60 frame, mốc xung âm thanh và thời lượng mux.
- `pnpm --dir apps/desktop exec playwright test` bấm mọi master và 19 mood cho mỗi master, kiểm tra sáu màu đã chọn và đo thao tác chọn đến lúc editor cập nhật, rồi kiểm tra tìm kiếm, chèn và undo. Phép đo browser không bao gồm độ trễ IPC, GPU và trình bày lên màn hình.

Ngày 11/12/2026, Playwright trên Edge đo tối đa 9,3 ms cho 40 thao tác chọn master và mood. Test DX12 cho cùng kết quả NV12 ở cả 12 họ transition sau khi tua. Bản MP4 720p30 dài hai giây có 60 frame, với đỉnh âm thanh của từng xung nằm trong một frame so với tâm clip tương ứng.

## Preset ECG và pulse

Circular ECG / Pulse Ring chạy hình P–QRS–T quanh vòng sáng; Linear ECG / Horizon Pulse chạy cùng hình xung ngang với vệt sáng tắt dần. Cả hai có bốn xung cao thấp xen kẽ với khoảng cách lệch, đỉnh nhọn, hõm sâu và một nhịp nảy phụ nhỏ; bass, onset và phổ tăng cường chúng mà không làm mất khác biệt giữa các đỉnh. Radial Spikes có gai thuôn theo từng dải phổ, Dual Mirror Wave có hai đường sóng đối xứng, Orbit Pulse Ring gồm ba quỹ đạo có pha riêng. Mỗi master dùng chung danh mục màu; vị trí, tỷ lệ, độ mờ và số dải phổ chỉnh trong Nhanh hoặc Viz; pan, zoom và kick trong FX. Gió tiếp tục điều khiển lớp hạt đã chọn.

Cả preview và xuất video dùng cùng shader Scene và bảng audio đã phân tích. Xung bắt ngay vào onset rồi giảm theo hàm mũ 115 ms, về 0 sau 460 ms, không tích lũy theo số frame đã phát. Có thể tua hoặc xuất đoạn mà không cần chạy bù. Kick điều chỉnh biên độ xung và vẫn giữ điều khiển camera hiện có; glow được vẽ cộng có giới hạn trước khi vẽ media overlay và tiêu đề.

## Neon Crown, Prism HUD và đèn sân khấu

Trong **Viz → Master Presets**, chọn **Neon Crown** để xem tám cụm gai phổ hướng vào và ra khỏi vòng sáng. **Prism HUD** có thang cung đứt đoạn, các đỉnh xung và hai dải sóng mảnh đan nhau. Cả hai dùng Midnight Neon mặc định; đổi mood để thay bảng màu mà không đổi ảnh nền. Nếu có ảnh giữa, vòng tự giãn ra để chừa chỗ cho ảnh.

**Đèn sân khấu** trong Viz hoặc Nhanh bật/tắt riêng các chùm tia quét chéo từ hai bên. Đèn dùng cùng nhịp đã làm mượt, không phụ thuộc vào khí quyển hoặc độ mờ của sóng. Có thể bật đèn trên ECG và các master khác. Hai master mới đặt `stageLights: true`; dự án cũ không có trường này mặc định tắt.

## Phổ nhạc · Studio

Mở **Viz → Master Presets** hoặc **Inspector → Phòng thu → Thư viện mẫu 4K**. Các master có `description` tạo thẻ Studio trực tiếp từ catalog thay vì lưu thêm các chỉ số vào `studio.json`. Chọn **Nhà xây dựng** để đổi kích thước, vị trí, độ mờ, độ rung kick và số dải. Dùng Viz để đổi một trong 19 bảng màu. Tên, thông số và thứ tự các master trước đây không đổi.

| Mẫu | Hình thái | Dải chính | Nhạc gợi ý |
| --- | --- | --- | --- |
| Orbit Relay | Vòng LED phân đoạn | Sub-bass, kick | House, techno |
| Iris Weave | Hai đường vòng giao nhau | Low-mid, high-mid | Synth-pop, chillwave |
| Capsule Rail | Cột bo tròn với chấm đỉnh | Bass, treble | Funk, R&B |
| Mirror Steps | Bậc sáng phản chiếu | Bass, high-mid | EDM, electro |
| Satin Delta | Dải lụa năm nếp | Low-mid, giọng hát | Ballad, soul |
| Phase Scope | Hai đường hiện sóng | High-mid, transient | Breakbeat, pop |
| Nova Dust | Hạt tỏa tròn | Sub-bass, kick, treble | Trap, dubstep |
| Photon Mesh | Lưới điểm nổi | High-mid, treble | Future bass, lo-fi |
| Studio Five | Năm thang năng lượng tương đối | Từ sub-bass đến treble | Broadcast, DJ |
| Quiet Wings | Hai viền dọc, giữa thoáng | Mid, treble | Cinematic, video dọc |

Các mẫu trên dùng `studio_spectra.wgsl` trong lượt Scene hiện có. Hai giá trị `color.zw` là đỉnh FFT đã làm mượt ở 250–800 Hz và 800–2000 Hz; ba dải còn lại lấy từ bộ phân tích hiện có (dưới 60 Hz, 60–250 Hz, trên 2 kHz). Thang Studio Five minh họa năng lượng, không phải máy đo LUFS. Mặc định FFT có attack 8 ms, release 90 ms; chấm đỉnh và hạt dùng xung có đuôi giảm dần. Không lấy đồng hồ để giả nhịp, nên khi im lặng vẫn thấy đường nét tĩnh. Trên PowerShell, đặt `$env:FC_STUDIO_HIRES='1'` trước bài kiểm thử `cargo test -p render-engine --test scene pulse_visualizers_render_distinct_audio_reactive_frames_on_gpu` để kiểm thêm 1080p ngang, dọc và 4K HDR (không phải benchmark FPS).

## Khí quyển

Trong **Viz** hoặc **Nhanh → Khí quyển**, chọn Màn lụa cực quang, Nắng xuyên mây, Hào quang trăng, Bokeh trôi, Tinh vân, Vân sáng mặt nước, Đồi nhung hoặc Vệt sáng điện ảnh. Mỗi kiểu dùng bảng màu hiện tại, chừa ảnh giữa, giảm sáng ở vùng tiêu đề và các đỉnh phổ. Chọn **Tắt** để bỏ riêng khí quyển, không tắt hạt hay đèn sân khấu.

Thanh **Gió** tác động đến hạt và cả tám hiệu ứng mới. Trường `color.xy` trong lượt Scene lần lượt chứa nửa kích thước ảnh giữa và gió. Chuyển động khí quyển lấy thời gian từ khung hình, độc lập với nhịp phổ âm thanh, để tua và xuất cùng một mốc không bị lệch.

## Part 09 integration

Text materials live in assets/presets/text.json and one text_lux.wgsl shader. Their native instanced pass runs after scene/director/layers and before bloom, so text glow participates in HDR post-FX. The Spike Halo master uses the distinct ID spike-halo and the supported radialBars visualizer with 144 bars. See [Part 09](09-text-karaoke.md).

## Part 10 integration

`studio.json` ánh xạ bảy gói trong Phòng thu tới chỉ số trong `masters.json`, khí quyển và hạt. Khi sắp xếp lại master, cập nhật các chỉ số này. Editor chép `SceneFx` vào dự án. WGSL trong Các lớp chỉ thay thân `layer.wgsl` và dùng lại `globals.wgsl` cùng `fullscreen.wgsl`. Mã được lưu trong `Project.layerShader`. See [Part 10](10-inspector-ai-packaging.md).
