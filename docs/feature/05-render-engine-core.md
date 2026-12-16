# Part 05 · HDR render graph

The Windows viewport and headless callers build a frame with `render_engine::graph::plan_frame(project, index, audio_table)` and submit it with `RenderGraph::render`. Supply the actual output attachment format to `RenderGraph::new`. Preview passes a physical viewport rectangle. A caller rendering to an sRGB texture passes `None` for the viewport. The exporter uses `render_hdr(plan, inputs)` to skip the presentation pass and borrow the linear post-FX view directly. The render crate exposes Part 04 types through `render_engine::media`. `video-exporter` re-exports this entry point. After submission, `hdr_output()` exposes the linear post-FX view for subsequent GPU encoding work.

## Pass order

```text
1  Background          mood / RGB / BT.709 NV12 / image + depth → scene A
2  Pre-compositions    active dependencies, children first     → pooled RGBA16F per composition
3  Main layers         ordered premultiplied compositing       → scene A/B
4  Bloom extraction    luminance threshold + Kawase downsample → half resolution
5  Bloom downsample    centre + diagonal taps                  → quarter resolution
6  Bloom upsample      axial + diagonal taps                   → half resolution
7  Post-FX             scene + bloom, CA, grading, vignette    → other scene target
8  Output              ACES filmic fit                         → sRGB attachment
```

Stages 2 and 3 expand to draws according to the scene. Empty pre-compositions yield transparent black. The texture pools reuse allocations between frames and are rebuilt on size changes. All intermediates use linear `Rgba16Float`. The output shader writes linear tone-mapped RGB and the sRGB attachment applies the transfer function once.

Supply `Background::Media` with an sRGB image view or Part 04's `Nv12Textures`. The NV12 branch converts limited-range BT.709 Y and interleaved UV to linear light. For depth parallax, pass the image, depth map and UV displacement to `Background::Parallax`. Image and video layers resolve their source IDs through `FrameInputs.media`. Post-FX controls are in `FrameInputs.fx`. Part 06 consumes the post-FX view for FFmpeg encoding. Text/karaoke rendering is integrated by Part 09.

## Frame timing and dependencies

Frame time in seconds is the frame index divided by the main composition frame rate. The optional audio table is sampled at its own analysis rate. Layer visibility uses the inclusive millisecond interval and preserves declaration order. A pre-comp layer targets a composition through `sourceId`. Declared `preCompositionIds` and layer references both participate in cycle detection. Each reachable active pre-comp is evaluated once per frame, even with multiple consumers. Missing sources and cycles return `AppError`.

Normal uses premultiplied source-over. Screen uses One and OneMinusSrc. Add uses One and One. Multiply on the opaque main scene uses Dst and OneMinusSrcAlpha. Exact Overlay and Multiply on a transparent pre-comp need the previous colour and alpha. They sample one ping-pong view and replace the other with the composited value.

## Shader ABI

| Group / binding | Resource and layout |
| --- | --- |
| 0 / 0 | 112-byte uniform. Bytes 0–15 hold time in ms, delta in ms, u32 frame index, f32 aspect ratio. Six linear RGBA vec4 colours follow in background, primary, secondary, accent, text, glow order. |
| 0 / 1 | Read-only storage. 256 f32 spectral bands, then six f32 metrics in sub-bass, bass, mid, high, RMS, onset order. |
| 1 / 0 | Dynamic uniform, 64 bytes per record. Four vec4 fields named options, color, transform and effects. Layer transform holds normalized translation XY and scale XY. Effects holds rotation in radians, opacity, backdrop blend selector and premultiplied-input flag. |
| 1 / 1–3 | Filterable 2D float views. Source, auxiliary (chroma, depth or bloom), and backdrop. Unused slots receive a dedicated placeholder. |
| 1 / 4 | Linear clamp sampler. |

The CPU packs draw records at the device's uniform-offset alignment and writes the complete array once per frame. The palette/time and spectrum buffers are each written once. No frame or FFT bytes cross JSON IPC.

## Editing WGSL

The renderer starts from embedded shaders. When present, it watches the sibling `assets/shaders` directory of the executable, falling back to the development workspace directory. The watcher uses nonrecursive create, modify and remove notifications, including atomic file replacements. Each module combines `globals.wgsl`, `fullscreen.wgsl` and a fragment file. Edits to shared files rebuild all dependent variants.

Compilation builds a candidate pipeline set. Naga maps parse locations back to the original file and one-based line and column. wgpu validation scopes catch GPU pipeline/interface errors. Only a successful batch replaces the live pipelines. The viewport emits diagnostics through `viewport-renderer-error`, and continues presenting with the last valid shaders.

## Verification

Run `cargo test -p render-engine` for DAG, timeline, uniform, shader and scene checks. The GPU integration test uploads NV12 planes, composites a Screen pre-comp, checks bloom changes pixels, rejects an invalid watched shader and verifies byte-identical output before accepting a corrected shader. It reports a skip if no adapter is available.

Run `cargo test -p render-engine --test scene gpu_4k_frame_budget -- --ignored --nocapture` on the target GPU. This draws at 3840 × 2160 with real pass timestamps, discards five warm-up frames, reports the median and p95 of twenty frames, and checks the median against 8 ms.


On the Windows DX12 host with Intel UHD Graphics 630, the isolated 4K benchmark measured 60.011 ms median and 69.372 ms p95. The 8 ms budget failed on this integrated GPU. A measurement on the specified mid-range GPU remains outstanding.

## Part 07 preview integration

The desktop renderer now plans frames from the editor project and transport position. The render-engine public API is unchanged. Timeline commits publish project snapshots; pointer-drag previews publish native snapshots at up to 30 Hz and release creates the undo entry. Preview frame planning receives the imported AudioFrameTable.

## Part 08 integration

The background stage can expand into scene synthesis, compute/instanced particles and camera/transition draws before composition layers. FramePlan carries resolved scene FX, normalized composition time and the active transition. See [Part 08](08-shaders-presets-fx.md) for shader ABI and catalog details.

## Part 09 integration

The graph now inserts glyphon coverage preparation and an instanced HDR text subpass after main layers and before the first bloom downsample. FramePlan carries LyricDocument, title/layout and f64 text_time_ms evaluated from frame/fps. Preview and render_hdr share this path, including half-open lyric intervals and deterministic audio onset. The original eight logical stages remain; text expands the main-layer stage. See [Part 09](09-text-karaoke.md) for the separate 112-byte instance ABI.

## Part 10 integration

`plan_frame` resolves enabled bindings on main and pre-comp draws. Desktop registers `script_runtime::evaluate` through `graph::EXPRESSION` at startup. `FramePlan::parallax_offset` supplies the same time-dependent UV shift in preview and export. `RenderGraph::set_layer_shader` compiles the project override transactionally. The built-in layer body returns when the override is cleared. See [Part 10](10-inspector-ai-packaging.md).
