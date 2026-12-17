# Part 06 · Headless video export

## Exporting a project

In the desktop **Export** dialog, use the current project or load a saved `.mvproj`. Set resolution, aspect ratio, frame rate and audio format. Select **Chọn nơi lưu…** to choose a new MP4 file in the Windows Save As dialog, or enter an absolute path to an existing folder or a new MP4 file, then choose **Add to queue**. Entering a folder names the MP4 after the project, adding a numeric suffix if that name is already used. The queue displays the full selected filename before rendering. Paths in loaded projects resolve against their project directory. Media source IDs for images and videos must resolve to local files or HTTP(S) URLs.

The queue checks the output directory by creating and removing a unique temporary MP4 before accepting a job. If a folder is protected, choose a user-writable location such as Videos. The dialog suggests the filename without retaining the protected directory; cancelling leaves the path unchanged. FC Studio never elevates privileges, silently redirects a job or replaces an existing output.

| Resolution | Landscape | Portrait | Square |
| --- | --- | --- | --- |
| 720p | 1280 × 720 | 720 × 1280 | 720 × 720 |
| 1080p | 1920 × 1080 | 1080 × 1920 | 1080 × 1080 |
| 1440p | 2560 × 1440 | 1440 × 2560 | 1440 × 1440 |
| 4K UHD | 3840 × 2160 | 2160 × 3840 | 2160 × 2160 |

## Rendering and readback

`video_exporter::export` takes an owned project snapshot, one export configuration, the probed encoder set, a cancellation flag and a progress callback. It sets the snapshot's main composition dimensions and rate. Frame count is `floor(duration_ms × fps / 1000)`. Frame index determines scene time and the lookup into the precomputed audio table. Image layers retain uploaded sRGB views. Video overlays sample clip-local time and a video background loops.

The Windows renderer requests a DX12 device without a surface or presentation clock. `RenderGraph::render_hdr` renders through post-FX. The compute shader reads that linear RGBA16Float view, applies the ACES fit and BT.709 transfer, then computes limited-range Y (16–235), Cb and Cr (16–240). Each invocation processes a 4 × 2 block, averages chroma over each 2 × 2 region and writes three little-endian words into tightly packed Y and interleaved UV planes.

One GPU storage buffer receives the packed image. Each submission copies it to one of three MAP_READ staging buffers. The producer registers a mapping callback and queues the submission index and slot for a dedicated writer. The writer waits for that submission, writes its mapped slice to FFmpeg stdin, unmaps it and returns the slot. When all three slots are occupied the producer waits. At UHD each slot is 12,441,600 bytes. The ring capacity is independent of frame count. Source media, precomputed audio analysis, renderer pools and encoder surfaces have separate memory costs.

## Encoding and audio

Install the FFmpeg and ffprobe sidecar pair as described in Part 04. Startup probes each encoder with a real single-frame encode. Each job verifies the requested dimensions and fps before rendering. H.264 tries `h264_nvenc`, `h264_qsv`, `h264_amf`, then `libx264`. HEVC tries `hevc_nvenc` before the H.264 fallback chain starting at QSV. ProRes produces an unsupported-codec error. The MP4 muxer and the H.264/HEVC bitstream both carry BT.709 signalling.

FFmpeg reads the original audio as a second input. When both project audio and muxing are enabled and a track is present, it resamples to 48 kHz, applies enabled global/master peaking EQ and master gain, and pads or trims to the video duration rounded to the nearest sample. Track-mode EQ affects analysis only. Audio defaults to AAC at 320 kbps. `losslessAudio` selects ALAC. Disabling muxing still permits audio-driven animation.

## Queue and binary IPC

`load_export_project` reads a project and resolves relative asset references. Each `enqueue_export` captures a snapshot and returns a job ID. A background FIFO worker runs one job at a time and accepts up to 32 waiting jobs. The UI sends `cancel_export(id)` for queued or active work. An active encoder is killed and reaped on cancellation. A unique sibling temporary file is published only after FFmpeg exits successfully. An existing destination is preserved.

Each job has a Tauri Channel carrying an ArrayBuffer. Offsets 1, 5 and 9 use little-endian encoding.

| Offset | Type | Meaning |
| --- | --- | --- |
| 0 | u8 | 0 queued, 1 running, 2 completed, 3 cancelled, 4 failed |
| 1 | u32 | Job ID |
| 5 | f32 | Submitted frames as a percentage of total |
| 9 | f32 | Submitted frames per elapsed second |
| 13 onward | UTF-8 | Resolved output path for queued packets, or a terminal diagnostic when present |

Progress updates run at up to 8 Hz. Completion follows mux finalization and publication. Closing the dialog leaves queued jobs running.

## Verification

```powershell
cargo test -p video-exporter --test export -- --nocapture
cargo test -p video-exporter --test export full_hd_and_4k -- --ignored --nocapture
ffprobe -v error -count_frames -show_entries stream=codec_type,codec_name,width,height,r_frame_rate,nb_read_frames,duration,color_space,color_transfer,color_primaries,color_range -of json output.mp4
```

The short test exports two seconds at 720p30 and checks the MP4 stream table, 60 frames, BT.709 limited-range signalling and the audio end time. The long test repeats the checks at 1080p60 and 4K60 with 10,800 frames each. On Windows the tests also sample the export process's private bytes after warm-up. That measure excludes the FFmpeg child and dedicated GPU memory.

The GPU unit test checks byte-for-byte Y and UV packing from a known red, black and white HDR pattern. The short integration test also reuses the first video as a background, exports square ALAC with a 440 Hz peaking filter, decodes the resulting audio and checks the measured gain. Cancellation after the fourth submitted frame must leave only the completed files in the output directory. Windows pipe writes use a 1 MiB buffer and chunks of at most 1 MiB.

## Recorded acceptance run

The Windows DX12 run with FFmpeg 9.1 passed the short export, HDR-to-NV12 byte checks, square ALAC/EQ export and active cancellation checks. The three-minute acceptance test passed both 1080p60 and UHD 4K60, with 10,800 video packets and frames declared by each MP4, limited-range BT.709 and audio duration within one 48 kHz sample.

| Output | Time to submit all frames | Export-process private bytes after warm-up |
| --- | --- | --- |
| 1080p60 | 237.2 s | 699,265,024–702,754,816 |
| UHD 4K60 | 1,010.4 s | 718,622,720–721,285,120 |

These debug-build measurements cover the test composition and exclude encoder finalization time from the submission timings. The complete two-output test took 1,251.26 seconds. Faster-than-real-time export remains an unmet performance target on this workstation. The memory samples cover the exporter process, with FFmpeg child and GPU memory requiring separate measurement.

Workspace cargo check, workspace cargo test, root pnpm typecheck and the desktop production build passed. Existing Cargo manifest warnings concern unused dependencies and workspace fields. The desktop dialog passed TypeScript and production compilation. Interactive desktop operation still needs a manual UI smoke test.

Part 06 synchronizes feature documents 01 (backward-compatible losslessAudio), 02 (desktop queue and channel) and 05 (render_hdr and media re-export). Feature documents 03 and 04 were reviewed against the reused audio and media APIs.

## Part 07 editor integration

Opening ExportQueue now snapshots the active editor project and export configuration. Loading a project from disk remains supported. Queue commands and progress packet layouts are unchanged.

## Part 08 integration

Headless rendering consumes the saved sceneFx and transition style through the shared graph. Integration tests compare packed preview and export bytes for every transition family and encode a two-second composition with twelve timed transitions.

## Part 09 integration

Headless export now renders native Vietnamese titles/lyrics through the same Part 09 text pass before NV12 conversion. Saved font paths are loaded by the renderer; load_export_project resolves relative font paths against the project directory. Fonts must remain available during export. The short MP4 integration fixture includes timed Vietnamese text, In/Out and beat-synchronized Wave Loop. The MP4 timing test decodes twelve frames and checks visible text on frames 3 through 8 inclusive.

## Part 10 integration

Desktop export uses the same binding evaluator and stem envelope as preview. Each job loads the saved layer WGSL before its first frame and uses the source-matched depth map. Keep the derived PNG and UMX files alongside transferred projects and update their references. `load_export_project` resolves relative source and derived paths against the project directory. The Windows packaging script supplies both FFmpeg tools. See [Part 10](10-inspector-ai-packaging.md).
