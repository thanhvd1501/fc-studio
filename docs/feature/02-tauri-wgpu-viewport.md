# Part 02: Tauri v2 + DX12 viewport compositing

This feature establishes the Windows host surface used by the preview. A native wgpu surface is created with the DirectX 12 backend and rendered underneath a transparent WebView2. React owns layout, controls and menus; the native renderer owns the preview pixels. Both layers use one logical CSS-pixel viewport contract.

## Architecture

The desktop backend creates a transparent Tauri window with a transparent WebView2. On Windows, the renderer starts on Tauri setup, obtains the main host HWND, and creates an unsafe raw-handle wgpu surface. It creates its wgpu::Instance with wgpu::Backends::DX12 (no backend fallback for this preview path), selects a compatible DX12 adapter/device and presents a swap chain to that host HWND. The composition order is:

1. DX12 render target fills the client area and presents the render graph output only inside the last accepted viewport rectangle.
2. Transparent WebView2 is positioned over the same client area. Its root background and the center viewport are transparent, so native pixels remain visible.
3. Top bar, left panel, bottom timeline and right inspector are opaque/interactive HTML surfaces. Menus are DOM elements with a higher stacking context and remain clickable over the native preview.

The native surface is clipped by the viewport rectangle rather than resized by React. This makes panel drags and aspect-ratio changes cheap and prevents a stale surface size from shifting the preview.

## Shared viewport contract

project-schema is the source of truth for the serializable ViewportRect DTO:

| field | type | meaning |
| --- | --- | --- |
| x, y | f64 | CSS-pixel origin relative to the Tauri client area |
| width, height | f64 | CSS-pixel extent |
| dpiScale | f64 | window.devicePixelRatio used for this measurement |

Serde uses camel-case JSON (dpiScale); generated TypeScript bindings are consumed by the frontend and must not be edited by hand. The Rust contract rejects non-finite values, negative dimensions and non-positive DPI. An off-screen origin is valid while a panel is being dragged. The render thread converts the logical rectangle to physical pixels using dpiScale, floors leading edges, ceils trailing edges and clamps to the surface bounds. A zero-sized or fully clipped rectangle is skipped.

React observes the center stage zone with a ResizeObserver. A single geometry publisher also listens to window resize, scroll and devicePixelRatio media-query changes; the native window emits viewport-scale-changed on Tauri scale-factor changes. It reads getBoundingClientRect() and devicePixelRatio, maps the result into client-area coordinates and sends the generated ViewportRect command. requestAnimationFrame coalesces repeated observer notifications; this is a control-plane update, not the render loop. Panel splitters and the aspect selector invalidate the same publisher after each drag/selection.

Supported aspect modes are 16:9, 9:16, 1:1 and FIT. The selected mode only changes the center layout rectangle; the native renderer receives the resulting rectangle, not a second aspect-specific coordinate system.

## Aspect-constrained preview frame

The center stage contains two nested elements. `viewport-zone` is the full-size, transparent, `pointer-events: none` stage area that the ResizeObserver watches. `viewport-frame` is the element the native surface is clipped to.

`aspectFrame(aspect, container)` in `src/viewportGeometry.ts` is a pure function that computes the preview frame for a mode:

- The frame is centred inside the container on both axes.
- A fixed mode fits its numeric ratio inside the container: the width is capped by the container width, the height by the container height, and the limiting axis decides the result. The frame therefore never exceeds the container.
- `FIT` uses the container bounds unchanged, so the preview fills the stage and the frame ratio follows the window.
- A degenerate container (zero or negative extent) yields a zero-sized frame. That is a valid `ViewportRect`; `ViewportRect::physical_clip` returns `None` for it and the renderer skips the draw.

The publisher applies the computed width and height to `viewport-frame` as inline pixels and only then measures it, so the DOM frame and the published rectangle can never disagree. The inline size is applied before measurement within the same animation frame, so switching modes never shows a stale or intermediate rectangle.

Verified ratios for a 367 x 596 container: 16:9 yields 367 x 207, 9:16 yields 335 x 596, 1:1 yields 367 x 367, FIT yields 367 x 596. Every mode stays centred and inside the container.

The aspect menu belongs to the toolbar and opens below its trigger, independent of the preview rectangle. This keeps it visible and clickable in narrow portrait modes. The frame retains `pointer-events: none`; editable title handles opt in to pointer events inside it.

## Tauri command surface

The viewport uses discrete control-plane commands, generated into src/types/bindings.ts:

- set_viewport_rect(rect: ViewportRect): validate and publish the latest logical viewport to the renderer. It resolves on success and returns a command error if validation or shared state access fails.
- set_preview_fps(fps: u32): set the native playback preview limit (30 or 60 FPS). This preference is saved in WebView local storage and is independent of Project and export FPS.
- watch_preview(events: Channel<PreviewState>): subscribe to the latest native preview state. This immediately replays the current state, including any startup error that happened before the WebView mounted.

WebView2 uses the opaque design backdrop (and any available still image) while DX12 is loading. Only a presented nonempty scene changes the state to `ready` and uncovers the native surface, without a blocking GPU fence wait. A lost or outdated surface returns to `loading` until the next presentation. If startup runs long, a status hint keeps the fallback visible without preventing recovery. A terminal error switches to `failed`, restoring the opaque fallback and showing the cause. Nonfatal shader and media warnings use `viewport-renderer-error` without covering valid frames. A scale-factor change is emitted as `viewport-scale-changed`. These are discrete changes, not per-frame JSON IPC.

The Rust binding registry uses `specta 2.0.0-rc.28`, `tauri-specta 2.0.0-rc.29` and `specta-typescript 0.0.15`. Regenerate with `cargo run -p desktop --bin export-bindings`; the generated `setViewportRect` wrapper invokes the native command and returns a status-tagged `Result` containing `AppError` on failure. `ViewportRect` is registered explicitly. The geometry helper checks its object with `satisfies ViewportRect`, preserving the finite numeric values it constructs.

## Render graph preview

The render thread creates the Part 05 graph on the surface device. Its HDR targets follow the accepted physical viewport size. The output pass clears the surface, then presents the ACES result inside that viewport. The starter scene uses a procedural depth background. The audio or editor transport determines the composition frame index independently of presentation. The Composition transport control labelled “FPS xem trước” limits playback preview to 30 FPS by default (60 optional); it does not rewrite the clip or export frame rate. While paused the last frame is held until a project edit, seek to a different frame, viewport change, restoration, or an async image/video/EQ result needs a redraw. Procedural effects follow the composition clock and freeze on pause. The renderer does not acquire the swap chain when the viewport is hidden or the window is minimized. Shader compilation errors reach the existing renderer error listener while presentation continues.


## Avoiding Win32 Airspace failures

- Keep one top-level transparent WebView2 over one native DX12 surface; do not embed HWND children inside WebView2.
- Keep Windows' native caption, resizing, and Snap. The main window requests a dark theme, with matching DWM caption/text/border colors on supported Windows versions. FC Studio skips the exact DWM overrides when high contrast is enabled.
- Keep the WebView2 root transparent and put opaque backgrounds on controls/panels only.
- Keep dropdowns and tooltips as HTML/WebView2 content with a z-index above panels. The aspect-ratio menu is positioned above the viewport and remains in the WebView2 input region.
- Do not place an additional native child window over the center viewport. Avoid WS_EX_TRANSPARENT tricks that make the WebView2 stop receiving input.
- Resize the native swap chain from Rust on window events; use the React rectangle only for clipping. On DPI changes, let the WebView2 update its CSS scale, publish the new rectangle and let the renderer resize its surface from the host client bounds.
- Treat Tauri scale-factor changes and host-client resize observations as repeatable state updates. Surface Lost and Outdated errors are reconfigured; device-loss recovery is not part of this probe. Never use unchecked user coordinates or unwrap()/expect() on the resize path.

## Manual smoke test

For development, run `pnpm --dir apps/desktop dev` from the repository root and then `cargo run -p desktop --bin desktop` in another terminal. Vite and the Tauri dev URL both use `127.0.0.1:1420`.

1. Start the desktop app on Windows 10/11 with WebView2 installed. The center should show a dark backdrop until the actual DX12 scene replaces it, never the desktop behind the window. The `data-preview` attribute on `.viewport-frame` must become `ready` on a working device; an unavailable device should produce a visible error without leaving a transparent hole.
2. Drag the left/right splitters and the bottom timeline edge. The preview must stay aligned to the center rectangle with no black flash, tearing or one-frame jump.
3. Select each aspect mode (16:9, 9:16, 1:1, FIT). Verify the clipped preview follows the new rectangle and panels remain clickable. The preview must stay centred in the stage and keep the selected ratio: 16:9 is wider than tall, 1:1 is square, 9:16 is taller than wide, FIT fills the stage. In the Inspector, the Viewport readout must change shape with each mode, not just its label.
4. Open the aspect-ratio dropdown in the Composition toolbar. Its menu must be visually above the preview and each item must respond to a click.
5. Move the window between monitors configured at 100%, 125% and 150%. Resize while crossing the boundary. Check that the viewport origin/size and preview edges remain aligned.
6. Toggle maximize/restore and minimize/restore. Confirm that a zero-sized or hidden center does not panic and that the preview resumes after restore.
7. Check that the status area reports the current DPI and surfaces any terminal renderer error.
8. In 9:16 mode, open **Đầu đề**, enter a song title under **Chữ trên video**, then drag the text on the DX12 preview. The WebView handles the drag and the native title follows.

## Verification

From the repository root:

    cargo check --workspace
    cargo test --workspace
    pnpm typecheck

The first two commands validate the Rust contract, command wiring and renderer code. The frontend command validates strict TypeScript against generated bindings. Run the manual smoke test on a Windows machine with at least two monitors (100%/125%/150%) before marking the feature complete.

Windows compilation uses the wgpu 24 API: adapter lookup returns an `Option`, `request_device` receives its trace-path argument separately, and render attachments have no `depth_slice` field. Tauri's native window exposes `hwnd()` directly. The authored `src-tauri/icons/icon.ico` supplies the Windows executable resource required by `tauri-build`, including during development; it is not an FFmpeg sidecar asset.

### Windows smoke result

On a 1440 x 900 client at 100% DPI, the running desktop app reported an 884 x 497.25 CSS-pixel frame in 16:9 mode. Selecting FIT updated the aspect control. WebView hit-testing resolved to a menu item where it overlapped the frame. Eight samples of the same preview pixel from the composited desktop changed over time, confirming visible animation. Capture the final desktop image with layered windows included when repeating this check.

Geometry checks covered all four aspect modes at 100%, 125% and 150%. Physical monitor transitions and presentation rate still require a multi-monitor and refresh-rate test.

## DPI transitions and event permissions

The main WebView has event listen and unlisten permissions. Each native scale-change notification schedules a fresh DOM measurement. The resolution media query re-arms with the current devicePixelRatio after every change, including consecutive moves from 100% to 125% to 150%. React releases event subscriptions on unmount, including subscriptions whose registration finishes after cleanup.

The geometry command carries fractional CSS coordinates and signed origins through IPC. Only the Inspector readout rounds for display. Rust applies scaling and clamps the resulting physical edges to the actual surface.

## Docs cũ đã cập nhật

Part 01 needs no revision. The shared schema, Cargo manifests, command signature and generated bindings are unchanged.

The Export button opens the Part 06 render queue. The generated desktop bindings include project loading, enqueue and cancellation commands. A per-job binary Tauri Channel carries status, percentage and fps. The viewport and export use independent GPU devices and clocks.

## Part 07 editor integration

The Timeline placeholder is replaced by Canvas tracks and discrete layer controls. Inspector visibility and AudioLibrary participate in the existing viewport layout. Renderer frame planning reads EditorState instead of a fixed default project, and time follows editor transport (MasterClock when audio is loaded). The editor binary channel is documented in feature 07; viewport commands remain unchanged.

The completed Studio controls include three Master Presets, five workspace panels, live Canvas meters and project status. Mic capture is controlled by editor_mic/editor_mic_stop. Viewport measurements react to Inspector visibility changes.

## Part 08 integration

Preview resolves the active background, image and video layers through the native media cache. The renderer releases the editor lock before media preparation and GPU submission. The Part 08 scene and director run in the shared HDR graph.

## Part 10 integration

Open **Canvas · Preview** below the Inspector tabs for the viewport readout. `validate_code` reports WGSL errors to the editor. The renderer compiles a candidate layer pipeline before replacing the active one. `analyze_media` runs on a worker and emits discrete `ai-progress` events. The binary viewport and audio packets stay unchanged. See [Part 10](10-inspector-ai-packaging.md).
