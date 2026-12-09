# Part 02: Tauri v2 + DX12 viewport compositing

This feature establishes the Windows host surface used by the preview. A native wgpu surface is created with the DirectX 12 backend and rendered underneath a transparent WebView2. React owns layout, controls and menus; the native renderer owns the preview pixels. Both layers use one logical CSS-pixel viewport contract.

## Architecture

The desktop backend creates a transparent Tauri window with a transparent WebView2. On Windows, the renderer starts on Tauri setup, obtains the main host HWND, and creates an unsafe raw-handle wgpu surface. It creates its wgpu::Instance with wgpu::Backends::DX12 (no backend fallback for this preview path), selects a compatible DX12 adapter/device and presents a swap chain to that host HWND. The composition order is:

1. DX12 render target fills the client area and draws the animated gradient test shader only inside the last accepted viewport rectangle.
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

The overlay test card and the aspect menu are siblings of `viewport-frame`, not children, so they are anchored to the stage instead of the preview rectangle. This keeps them visible and clickable in narrow portrait modes where the frame is much narrower than the stage. The frame keeps `pointer-events: none`; the overlay card sets `pointer-events: auto`.

## Tauri command surface

The desktop backend exposes one discrete control-plane command, generated into src/types/bindings.ts:

- set_viewport_rect(rect: ViewportRect): validate and publish the latest logical viewport to the renderer. It resolves on success and returns a command error if validation or shared state access fails.

Renderer setup is handled during native window setup; surface resize and recoverable Lost/Outdated frames are handled on the render thread. A terminal renderer error is emitted as viewport-renderer-error. A scale-factor change is emitted as viewport-scale-changed. There are no other frontend commands in this part. Per-frame data is not sent over JSON IPC; the gradient animation is driven by a Rust/wgpu time uniform.

The Rust binding registry uses `specta 2.0.0-rc.28`, `tauri-specta 2.0.0-rc.29` and `specta-typescript 0.0.15`. Regenerate with `cargo run -p desktop --bin export-bindings`; the generated `setViewportRect` wrapper invokes the native command and returns a status-tagged `Result` containing `AppError` on failure. `ViewportRect` is registered explicitly. The geometry helper checks its object with `satisfies ViewportRect`, preserving the finite numeric values it constructs.

## Animated gradient shader

The smoke shader is a small WGSL vertex/fragment pair. The fragment computes a time-varying two-colour gradient; a physical-pixel scissor rectangle confines draw calls to the viewport. A fixed-step animation frame counter supplies seconds as frame/120. Presentation uses FIFO when supported and the uniform never touches React state, React effects or the DOM. The viewport command updates shared geometry; the render thread derives the scissor rectangle from the latest accepted value. This path is deliberately a compositing probe, not the final video renderer.

## Avoiding Win32 Airspace failures

- Keep one top-level transparent WebView2 over one native DX12 surface; do not embed HWND children inside WebView2.
- Keep the WebView2 root transparent and put opaque backgrounds on controls/panels only.
- Keep dropdowns and tooltips as HTML/WebView2 content with a z-index above panels. The test aspect menu is positioned above the viewport and remains in the WebView2 input region.
- Do not place an additional native child window over the center viewport. Avoid WS_EX_TRANSPARENT tricks that make the WebView2 stop receiving input.
- Resize the native swap chain from Rust on window events; use the React rectangle only for clipping. On DPI changes, let the WebView2 update its CSS scale, publish the new rectangle and let the renderer resize its surface from the host client bounds.
- Treat Tauri scale-factor changes and host-client resize observations as repeatable state updates. Surface Lost and Outdated errors are reconfigured; device-loss recovery is not part of this probe. Never use unchecked user coordinates or unwrap()/expect() on the resize path.

## Manual smoke test

1. Start the desktop app on Windows 10/11 with WebView2 installed. The app should open quickly with a transparent center and a moving gradient visible behind it.
2. Drag the left/right splitters and the bottom timeline edge. The gradient must stay aligned to the center rectangle with no black flash, tearing or one-frame jump.
3. Select each aspect mode (16:9, 9:16, 1:1, FIT). Verify the clipped gradient follows the new rectangle and panels remain clickable. The gradient must stay centred in the stage and keep the selected ratio: 16:9 and 1:1 are wider than tall, 9:16 is taller than wide, FIT fills the stage. In the Inspector, the Viewport readout must change shape with each mode, not just its label.
4. Open the test dropdown over the center. Its menu must be visually above the gradient and each item must respond to a click.
5. Move the window between monitors configured at 100%, 125% and 150%. Resize while crossing the boundary. Check that the viewport origin/size and gradient edges remain aligned.
6. Toggle maximize/restore and minimize/restore. Confirm that a zero-sized or hidden center does not panic and that the gradient resumes after restore.
7. Check that the status area reports the current DPI and surfaces any terminal renderer error.
8. In 9:16 mode, open the overlay test card and press "Test click". The card overlaps the DX12 preview rectangle, and the click must be received by the WebView rather than the native surface.

## Verification

From the repository root:

    cargo check --workspace
    cargo test --workspace
    pnpm --dir apps/desktop typecheck

The first two commands validate the Rust contract, command wiring and renderer code. The frontend command validates strict TypeScript against generated bindings. Run the manual smoke test on a Windows machine with at least two monitors (100%/125%/150%) before marking the feature complete.

Windows compilation uses the wgpu 24 API: adapter lookup returns an `Option`, `request_device` receives its trace-path argument separately, and render attachments have no `depth_slice` field. Tauri's native window exposes `hwnd()` directly. The authored `src-tauri/icons/icon.ico` supplies the Windows executable resource required by `tauri-build`, including when packaging is disabled; it is not an FFmpeg sidecar asset.

## Docs cũ đã cập nhật

No Part 01 Rust code, struct, `Cargo.toml` entry or Tauri command was changed by the aspect-constrained layout work. `ViewportRect`, `project-schema` and the `set_viewport_rect` command are unchanged, so `docs/feature/01-workspace-schema.md` stays accurate as written and needs no revision.

The changes in this pass are frontend-only and confined to `apps/desktop`:

| File | Change |
| --- | --- |
| `apps/desktop/src/viewportGeometry.ts` | Added the pure `aspectFrame()` helper and the `AspectFrame` type |
| `apps/desktop/src/App.tsx` | Split the preview into a watched `viewport-zone` and a constrained `viewport-frame`; publish the frame rectangle |
| `apps/desktop/src/styles.css` | Centred the frame in the stage and moved the frame-relative overlays to the stage |

No generated binding changed: `ViewportRect` keeps the same shape, so `apps/desktop/src/types/bindings.ts` is byte-identical and `cargo run -p desktop --bin export-bindings` is not required.







