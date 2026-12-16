# Part 04: Image assets and NV12 video decoding

`media-decoder` owns image bytes, decoded video frames and the GPU textures derived from them. Its only internal crate dependency is `project-schema`; frame planes are native data and are not serialized into the project or sent through JSON IPC.

## Image and URL cache

`ImageAssetManager` accepts local file paths and HTTP(S) URLs for PNG, JPEG and WebP. A bounded worker performs file reads/downloads and image decoding away from the render thread. Inputs are checked against configured byte and dimension limits before decode, and CPU cache bytes are reserved before full pixel allocation. File keys are lexical absolute paths without synchronous filesystem canonicalization; symlink aliases can occupy separate entries. URL requests use the Rust HTTPS-capable HTTP client and are keyed by normalized URL with the fragment removed; callers can supply a cache configuration and status is reported asynchronously to the layer owner.

Each requested layer owns a cache reference. Removing a layer invalidates its pending completion and releases its CPU/GPU cache ownership; a texture `Arc` already borrowed by a renderer remains alive until that renderer drops it. Identical sources can share decoded storage and a GPU texture. Cache budgets and worker queues are bounded so repeated layer edits cannot accumulate unbounded image data or jobs. `usage()` reports managed pixel-byte estimates, including external `Arc<DecodedImage>` and `Arc<ImageTexture>` owners; GPU-driver allocation overhead, bind groups and independently cloned raw wgpu handles are outside that accounting. Keep renderer ownership in the provided wrappers when enforcing the cache budget.

Defaults are 64 MiB per encoded source, 64 million decoded pixels, 512 MiB each for managed CPU/GPU storage, eight pending jobs and one pending completion. HTTP requests have a 20-second timeout and at most eight redirects. `poll()` installs completed assets; `status()`, `image_for_layer()` and `upload_layer()` expose the result. `remove_layer()` and `clear()` cancel ownership; `retry_layer()` retries a failed source. Manager shutdown joins its worker, so an in-progress HTTP operation may take until its timeout. Encoded bodies and decoder scratch memory are additional bounded working storage beyond managed RGBA bytes.

GPU texture creation and upload happen on the renderer side. Static RGBA image textures use the sRGB format when appropriate. Video uses `Nv12Textures`: full-size `R8Unorm` luma (Y), plus a half-width/half-height `Rg8Unorm` interleaved chroma (UV) plane. NV12 dimensions must be even and nonzero; plane sizes and uploaded bytes are validated. A render shader samples both planes and applies the configured YUV-to-RGB conversion.

## FFmpeg sidecar and frame layout

Video decoding is through the separately shipped `ffmpeg.exe` command-line sidecar; no FFmpeg C-FFI crate is linked. Place `ffmpeg.exe` and its companion `ffprobe.exe` beside the application executable. `ffprobe` reports video stream dimensions, duration and frame rate before frame allocation. `FfmpegSidecar::with_path` accepts an explicit path; `discover` also checks `FC_STUDIO_FFMPEG`, bundle subdirectories, the development `.tools/ffmpeg` directory and PATH. Hardware decode requests prefer `d3d11va` on Windows and retain a software decode fallback. The FFmpeg distribution and its licensing/redistribution obligations are managed by the application packager. URL video inputs are restricted to HTTP(S); arbitrary FFmpeg protocols are not accepted.

Frames are packed NV12 bytes: Y is `width × height`, UV is `width × height / 2`, with one interleaved U/V pair for every 2×2 luma region. FFmpeg normalizes output to limited-range BT.709; `NV12_TO_LINEAR_WGSL` supplies conversion to the render engine's linear intermediate space. Individual frame staging is capped at 256 MiB. The process output is read into a bounded four-frame ring. Decoding drains process output and diagnostics and terminates/reaps the child when cancelled or when the decoder is dropped. FFprobe output and diagnostics are bounded and probing has a deadline; network input has a read timeout. Windows sidecars use `CREATE_NO_WINDOW`. The Windows rawvideo stdout pipe requests a 1 MiB buffer. The Preview worker fills Y and UV directly, reusing the oldest ring slot once all four slots have been allocated. Reads run outside the ring lock. FFmpeg uses four filter threads and a single rawvideo output thread per stream. CPU-plane transfer is an implementation of the CLI rawvideo contract; applications may benchmark it on target hardware before promising real-time throughput.

## Preview and export contracts

Preview requests are asynchronous and carry a `playhead_ms` target. Newer targets supersede obsolete queued preview work, returned frames report their sampled timestamp/index, and looping playback uses FFmpeg input looping so a background clip can continue without a user-visible end pause. Preview is latest-frame oriented and may skip intermediate requests when the render thread falls behind; the four-frame memory bound still applies.

`request()` rounds milliseconds to the nearest source CFR frame; `request_frame()` accepts an index directly. Looped preview indices remain absolute across the entire timeline, matching looped Export at the same FPS; they are not reduced modulo a rounded source duration. FFmpeg samples its continuously looped presentation timestamps, preserving agreement even for VFR clips and non-integral loop durations. `newest_frame()` returns that requested frame when ready, while `frames()` snapshots the bounded look-ahead ring. Nearby forward updates and repeated targets reuse the running process, including while starting up; distant/backward seeks cancel obsolete decoding. `last_error()` and `process_starts()` expose diagnostics. A cached frame needs no new decode. `newest_frame_shared()` returns an immutable `Arc<Nv12Frame>` for renderer uploads without copying pixels. Holding a handle past eviction retains those planes and the worker allocates a replacement slot. The existing `newest_frame()` and `frames()` APIs return owned copies; callers must release those snapshots to keep their own memory bounded.

Export is ordered and lossless. A rational frame rate and requested duration determine the frame count as `floor(duration_ms × fps_num / (1000 × fps_den))`. For every index `i` in `0..frame_count`, the requested sample time is exactly `t = i × fps_den / fps_num` seconds. Export returns frame `i` in order, with the corresponding index and NV12 planes; it does not apply preview's latest-frame replacement policy. Seek/restart and timestamp normalization must preserve this contract for variable-frame-rate sources as well as constant-rate clips.

`ExportDecoder::open()` creates a finite stream; `open_looped()` repeats a background across a longer export duration. `next_frame()` returns each requested frame or an error for premature EOF rather than silently shortening the export. `frame(i)` supports random access: recent frames come from the ring, and backwards cache misses replay the CFR sequence from the beginning for accuracy. This seek policy is deterministic but can be expensive for long videos; sequential `next_frame()` is the intended export hot path. An ordinary finite export longer than the source returns an error; use the looped constructor when repetition is desired.

## Verification and limits

The crate tests layout validation, cache eviction/layer release, URL and image loading, real sidecar decoding, looping and exact export frame count on generated clips. Lossless indexed-pixel fixtures check exact seek content; VFR fixtures verify presentation-time sampling and Preview/Export equality across uneven loop boundaries. The HTTP video integration test exercises a real local Range-capable origin and reports URL failures through `AppError`. A hardware-specific two-stream 1080p60 CPU/RAM threshold must be measured on a representative Windows machine with a supported GPU and FFmpeg build; portable unit tests cannot certify that performance envelope.

From the workspace root, run `cargo check --workspace`, `cargo test --workspace` and `pnpm --dir apps/desktop typecheck`. For packaging, verify the intended `ffmpeg.exe` is present beside the shipped app and smoke-test `d3d11va` plus software fallback on Windows.

On the Windows test host, a 180-second debug-build run with FFmpeg 9.1 exercised a looping H.264 background and finite H.264 overlay, both 1920 x 1080 at 60 fps, tagged limited-range BT.709. Set `FC_STUDIO_STRESS_SECONDS=180` for this run. The shared-frame API returned the requested index on 10,724 and 10,729 of 10,800 playhead updates respectively, including cold startup. Each decoder started one process. Across 86 two-second samples after startup, the test process and both FFmpeg children together averaged 11.21% of machine CPU (12 logical processors). Their combined private bytes ranged from 493 to 523 MiB and ended at 518 MiB. These measurements cover the decoder workload. Input color conversion, hardware, and the rendering workload affect application-level performance.

Explicit hardware checks are `cargo test -p media-decoder --test nv12_gpu -- --ignored`, `cargo test -p media-decoder --lib dx12_texture_cache -- --ignored`, and `cargo test -p media-decoder --test preview_stress -- --ignored --nocapture`. The integration tests look for `FC_STUDIO_FFMPEG`, the workspace development sidecars, and the runtime discovery locations including PATH. A missing installation produces a skip diagnostic. An invalid explicit path or incomplete development pair fails the test.

`cargo clippy -p media-decoder --all-targets` is clean for this crate. The NV12 even-dimension guards use `is_multiple_of(2)` rather than a `% 2 != 0` comparison in `gpu.rs`, `video.rs` and the preview stress test, and the image-cache limit test builds its configuration in a single struct expression, so no clippy lint is raised by the crate or its test targets.

## Earlier feature documentation synchronized

- `01-workspace-schema.md`: implemented media-decoder responsibility, compatible pinned Specta versions, actual Rust binding export command, generated DTO/result behavior. No `.mvproj` schema fields changed.
- `02-tauri-wgpu-viewport.md`: binding generation plus the Windows wgpu 24/Tauri API compatibility corrections and required executable icon resource used to restore workspace quality gates.

A pre-existing audio compilation error was corrected from an integer `0` to the required floating-point `0.0` in the sub-bass band call; its behavior and schema are unchanged. Part 03 documents the audio path separately in `03-audio-engine.md`.

Part 05 borrows `Nv12Textures` through `render_engine::Media::Video` and sRGB image views through `Media::Image`. Both can feed the background or a visible media layer. The decoder retains ownership of the uploaded planes.

Parallel video tests use a process-local sequence in each fixture filename so tests started within one Windows clock tick own independent clips.

## Part 08 integration

The desktop preview binds cached sRGB images and asynchronous PreviewDecoder NV12 frames to both background and clip-local layer inputs. Background video loops. The media decoder API is unchanged.

## Part 10 integration

The Windows bundle stages both `ffmpeg.exe` and `ffprobe.exe`. Preview and export use a separate image-cache slot for the generated grayscale PNG when the saved source matches the current background. The image texture and the depth texture go to `Background::Parallax`. Changing the source stops the old map from affecting the new background. See [Part 10](10-inspector-ai-packaging.md).
