# Part 01: Cargo workspace and project schema

This document describes the initial workspace and the Rust-to-TypeScript project contract. The shared Rust types in `crates/project-schema` are the source of truth; generated TypeScript bindings are build output and must never be edited by hand.

## Workspace layout

The root `Cargo.toml` is a Cargo resolver 2 workspace with eight Rust crates and the Tauri backend:

| Package | Responsibility in this part | Internal dependencies |
| --- | --- | --- |
| `project-schema` | Project file contract, validation, JSON I/O and edit history | None |
| `audio-engine` | Canonical PCM decoding, WASAPI playback/capture, biquad EQ and deterministic waveform/FFT analysis | `project-schema` |
| `media-decoder` | Asynchronous image/URL asset cache, GPU texture ownership, FFmpeg NV12 video decode for preview and deterministic export | `project-schema` |
| `text-karaoke` | Native Vietnamese shaping, LRC/SRT and HDR karaoke | `project-schema` |
| `render-engine` | Shared HDR frame planning, GPU compositing, post-FX and shader reload | `project-schema`, `audio-engine`, `media-decoder`, `text-karaoke` |
| `script-runtime` | Rhai sandbox and Naga WGSL validation | `project-schema` |
| `video-exporter` | Headless HDR to NV12 rendering and FFmpeg encoding | `project-schema`, `render-engine`, `audio-engine` |
| `ai-pipeline` | DirectML depth and stem inference | `project-schema` |
| `desktop` (`apps/desktop/src-tauri`) | Tauri v2 application backend, render queue and generated bindings | `project-schema`, `render-engine`, `video-exporter`, `audio-engine`, `text-karaoke`, `script-runtime`, `ai-pipeline` |

The frontend lives in `apps/desktop`; its package scripts use React 19 and strict TypeScript. The engine crates were introduced incrementally; `media-decoder` is implemented in Part 04 and its dependencies follow the same one-way edge to `project-schema`. The crate layout continues to follow `AGENT.md` without dependency cycles. Shared schema and supporting library versions are declared centrally in the workspace manifest.

## Project data model

An `.mvproj` file is UTF-8 JSON. `Project` is its root and contains schema identity, the main composition ID, all compositions, mood and title metadata, audio and lyric settings, transitions, and export configuration. Serialize with `Project::to_json()` and load with `Project::from_json()`; both APIs return `Result` and validate project invariants.

```text
Project
├── compositions: Composition[]
│   ├── role: Main | PreComp
│   ├── layers: Layer[] ├── transform / blend mode / audio bindings
│   ├── preCompositionIds: string[]
│   └── renderPasses: RenderPass[]
├── moodPalette: MoodPalette
├── quickMetadata: QuickMetadata
├── audioSettings: AudioSettings └── BiquadBand[]
├── lyricDocument: LyricDocument └── LyricLine[] └── LyricWord[]
├── transitions: TransitionClip[]
└── exportConfig: ExportConfig
```

All shared model structs and enums derive Serde serialization/deserialization and `specta::Type`; JSON field names use `camelCase`, while enum variants serialize as lower camel case. Composition and layer times use milliseconds in `u32`; geometry, opacity, audio levels, and animation values use floating-point values. `Project::validate()` checks that the project has exactly one referenced main composition, non-empty composition/layer IDs and names, valid composition dimensions and frame rates, valid layer timing, and opacity within `[0, 1]`.

The schema includes five blend modes (`Normal`, `Screen`, `Add`, `Multiply`, `Overlay`), six title layouts, image/video background and logo references, Biquad EQ bands and application mode, enhanced LRC/SRT/plain-text lyric formats, per-word timings, `In`/`Out`/`Loop` lyric animation settings, text material controls, transition clips, and export aspect ratios (`16:9`, `9:16`, `1:1`) and resolutions (`720p`, `1080p`, `1440p`, `4K`). The default export configuration is 1080p, 60 fps, H.264.

`crates/project-schema/tests/fixtures/full-project.mvproj` is the representative round-trip fixture. It exercises a main composition with a pre-composition, layers and audio bindings, mood and quick metadata, EQ, timed karaoke words, animation/material settings, a transition, and export configuration.

## Undo and redo

`CommandStack::new(limit)` creates bounded snapshot history (`Default` retains 100 edits). Apply a named edit through `execute(label, &mut project, closure)`. The closure returns `Result<(), AppError>`; failed edits restore the original project, unchanged edits are not added to history, and a new successful edit clears the redo branch. `undo` and `redo` return `Result<Option<String>, AppError>` with the applied command label when an operation succeeds. They detect out-of-band project changes and report `history_conflict` rather than overwriting those edits. Use `can_undo`, `can_redo`, `undo_label`, `redo_label`, `clear`, and `state` to inspect or clear history. `CommandStackState` is the serializable `specta` DTO for exposing history availability and labels to the UI; the snapshot journal stays in Rust.

## TypeScript binding generation

Rust commands and schema types are registered with `tauri-specta` in the desktop backend. The compatible pinned pair is `specta = 2.0.0-rc.28` and `tauri-specta = 2.0.0-rc.29`, with `specta-typescript = 0.0.15` as the exporter. The command registry explicitly registers `Project`, `CommandStackState` and `ViewportRect`, so the complete model remains available even when a type is not an argument of the current command set.

Run `cargo run -p desktop --bin export-bindings` after changing a public Rust type or command. It exports `apps/desktop/src/types/bindings.ts` directly from the same Rust registry used by the app. Debug application startup also regenerates the file. Review the generated diff, but do not edit the output manually. The desktop typecheck consumes this generated file so drift between the Rust contract and TypeScript is caught during verification. Command wrappers use `ErrorHandlingMode::Result`, returning a status-tagged success/error value with the generated `AppError` type; no placeholder command wrappers are maintained by hand. Media frames and image bytes remain native assets and do not become shared JSON schema types.

The exporter represents JSON floating-point values as `number | null` to account for non-finite Rust floats during serialization and can generate separate serialize/deserialize aliases for Serde's optional fields. Rust validation remains authoritative. Frontend construction helpers use `satisfies` against the generated DTO to check its shape while preserving their narrower inferred numeric values.

Part 02 adds the serializable ViewportRect DTO to project-schema and registers set_viewport_rect(ViewportRect) with tauri-specta. The generated frontend binding is the only TypeScript definition of this shared viewport contract. ViewportRect describes transient editor layout and is not part of the .mvproj Project data model.

## Verification

From the repository root, run:

```powershell
cargo check --workspace
cargo test --workspace
pnpm --dir apps/desktop typecheck
```

The schema integration tests load and round-trip the complete `.mvproj` fixture, check validation failures and exercise transactional undo/redo, branching, rollback, and external-edit conflict handling.


Part 06 adds the optional JSON field `losslessAudio` to `ExportConfig`. Older projects default to AAC. Set it to true to request ALAC in MP4.

## Part 07 editor integration

The binding registry now includes editor_connect, editor_update, editor_transport and editor_audio. These use the existing Project model; no saved schema fields changed. EditorPacket is an opaque binary response type. Regenerate bindings through export-bindings as before.

Part 07 also registers editor_mic and editor_mic_stop. These use primitive command arguments/results and do not extend the saved schema. Master presets reuse generated MoodPalette.

## Part 08 integration

Project gains optional sceneFx and TransitionClip gains optional style. Missing fields load as None in earlier project files. SceneFx, TransitionStyle and effect enums live in project-schema and are exported by the binding generator. A project stores resolved shader settings, palette and transition parameters.

## Part 09 integration

Part 09 replaces the text-karaoke placeholder with native shaping/rendering and lyric parsing. LyricDocument gains serde-defaulted TextSettings (mode, phase durations, beat sync, preset and external font paths). Project validation checks lyric IDs, timings and material ranges; legacy word records without spaces remain accepted. FontEntry and four text commands are generated by the same binding registry. See [Part 09](09-text-karaoke.md).

## Part 10 integration

`Project` adds optional `depthMap`, `stems` (each a `DerivedAsset` with source and path) and `layerShader`. `AudioBinding` accepts `signal`, `min`, `max`, `attack`, `release` and `expression`. Missing signal preserves additive legacy bindings. Desktop `editor_commit` owns `CommandStack` and writes the validated snapshot to `autosave.mvproj`. `recover_project` reads that file. Regenerate bindings after schema edits. See [Part 10](10-inspector-ai-packaging.md).
