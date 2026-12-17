# Part 09 — Text, Vietnamese shaping and karaoke

## Chữ trên video / title cards

Open **Đầu đề → Chữ trên video**. Type a song title and artist, then enter
one or more quotes (up to six, with line breaks). **Điền chữ mẫu** is an
optional starting point on a blank card. Choosing any of the ten layouts
changes typography and placement but never the strings or karaoke cues.
**Tâm sen**, **Ngà trăng**, and **Dư âm** place the song name in a ring.
Choose **Bờ xa** or **Chạng vạng** to keep the centre clear for cover art.

Focus a field or select its text in the preview. Drag inside the preview to
move that field alone; use arrow keys for 0.1% steps or Shift+arrow for 1%.
The position panel provides centre X/Y, width and height as percentages of
the visible frame. Drag updates use the transient native preview channel;
release creates one undo entry. **Hiện chữ** hides a card without deleting it.

The optional `quickMetadata.titleCard` stores typed layout boxes and quote text.
Song and artist reuse `songTitle` and `artistOrChannel` from Quick settings.
A missing card means legacy title behaviour; a disabled card suppresses
static text. Card text is independent from timed lyrics and visible from
frame zero. The native text pass shapes cards and cues in the same atlas;
only glyph origins change on a position-only edit. Font size is a maximum
at a 1080-pixel short edge; long text wraps or shrinks to fit. Preview and
export use the same coordinates and renderer. WebView handles are editor
controls only, not part of the output.

## Native pipeline

`text-karaoke` depends internally only on `project-schema`. It uses cosmic-text 0.12, glyphon 0.8, fontdb 0.16 and the existing wgpu 24 device. `FontSystem` loads installed Windows fonts and performs advanced shaping with fallback. UTF-8 cluster offsets are retained; combining marks are not independently re-shaped as individual characters. Text is shaped at physical output resolution and glyphon's atlas rasterizes coverage. A native coverage attachment feeds an instanced material pass into the linear RGBA16Float scene before bloom and ACES. No text pixels cross JSON IPC or return to the CPU during export.

The render graph uses the same `TextPass` in `render` and `render_hdr`. `FramePlan.text_time_ms` retains f64 frame-derived time, with cue visibility `[start, end)`. Seeking has no accumulated animation state. The onset value comes from the existing deterministic audio frame table. Durations set In/Out envelopes; Loop uses `loopMs`, and beat-sync drives motion amplitude from onset. In legacy projects the existing title is rendered when the lyric document has no cues, with its saved title layout. Simultaneous subtitle cues stack upwards.

The frame planner selects active cues before shaping. Font size uses a 1080-pixel short edge as its reference. Swash rasterizes shaped glyphs including signed bearings. Glyphon packs isolated masks into a sheet with a transparent gutter. Each draw uses the original ink rectangle and a shared cluster pivot so accents follow the base during scale, slide and wave. The sheet and instance buffer are cached until the visible cues, text settings or output dimensions change.

## Fonts

`text_fonts` enumerates unique family names. Classification uses the monospaced flag, OpenType OS/2 family class and PANOSE, then family-name hints. The picker merges installed fonts with the saved font files. The UI supports all six filters, including Tất cả. In **Đầu đề → Phông chữ**, choose a family or browse, drop or paste a local `.ttf`/`.otf` file. `text_import_font` rejects invalid files before changing the project. Font files remain external project assets and must accompany a moved project. Relative paths loaded from a project file resolve against the project directory.

Preview and export both use the closest available weight, stretch and style **in the selected family** before shaping. This prevents a requested weight of 600 from silently selecting another family when only regular or bold is installed. Missing previously imported files no longer block the system catalog or renderer. The picker indicates when the selected family is missing and shows the fallback (Segoe UI, Arial or DejaVu Sans if available) without changing the saved selection. To inspect the actual text, seek to a visible cue or past its entrance fade.

## Saved contract and editing

`LyricDocument.settings` is serde-defaulted for old projects. `TextSettings` stores karaoke/subtitle mode, in/out/loop milliseconds, beat-sync, material preset ID and font file paths. Existing `LyricAnimationConfig` selects independent In/Out/Loop algorithms. The schema validates IDs, ranges, material values and ordered word timing. `LyricLine::word_ranges` accepts legacy words without their separating whitespace and maps them to original UTF-8 byte ranges.

The six Đầu đề tabs are Cử động, Lớp phủ, Phông chữ, Phong cách, LRC and Thời gian. Discrete edits use the existing Zustand project history and native publication. Editing line text clears stale word timing. Boundary edits preserve the words within the cue; word-boundary controls preserve adjacent timing constraints. Changing subtitle/karaoke mode preserves all cue and word timestamps. No animation runs through React state.

Commands `text_fonts`, `text_import_font`, `text_parse`, `text_serialize` are registered with tauri-specta. Regenerate with `cargo run -p desktop --bin export-bindings`; never edit TypeScript DTOs by hand.

## Parser and interchange

`parser::parse(source, format)` and `parser::serialize(document, format)` return `Result<_, AppError>`.

- LRC: line timestamps, repeated line tags, metadata, signed millisecond offset and 1–3 fractional digits. Untimed final lines receive a five-second end; earlier lines end at the next timestamp.
- Enhanced LRC: `<mm:ss.xxx>` word starts and terminal end tags. Word strings preserve spacing. Explicit gaps can be represented by an end tag before the next start tag. Repeated line tags combined with word timing are rejected as ambiguous.
- SRT: optional numeric cue ID, `hh:mm:ss,mmm --> hh:mm:ss,mmm`, multiline cue text, BOM and CRLF input. Overlapping cues retain independent timing.
- Plain text: five-second placeholder cues, editable afterwards.

Classic LRC (lrc) writes [start]text and infers ends on import. Enhanced LRC writes terminal tags to preserve end times and gaps. Applying lyrics extends the main composition to cover the last cue. SRT has no word-level timing, so exporting to SRT retains only line boundaries. Invalid/overflowing timestamps and inverted intervals produce errors rather than panics. LRC export flattens multiline subtitle text to spaces.

## GPU ABI

`GlyphInstance` is repr(C), Pod, 80 bytes; the GPU array uses a 112-byte GpuGlyph stride:

| Offset | Field |
| --- | --- |
| 0 | rect: vec4<f32>, physical x/y/width/height |
| 16 | char_index: u32, Unicode scalar index from the shaped UTF-8 cluster |
| 20 | in_progress: f32 |
| 24 | out_progress: f32 |
| 28 | loop_phase: f32 |
| 32 | karaoke_fill: f32, clamped per-character sweep |
| 36 | beat_energy: f32 |
| 40 | preset: u32 |
| 44 | flags: In bits 0–3, Out bits 4–7, Loop bits 8–11, beat-sync bit 12 |
| 48 | color: vec4<f32>, source sRGB tint |
| 64 | effects: vec4<f32>, glow, extrusion, cluster rank, normalized rank |
| 80 | uv_screen: vec4<f32>, atlas pixel origin and output dimensions |
| 96 | cluster: vec4<f32>, shared cluster x/y/width/height |

Bindings: coverage texture at 0, filtering sampler at 1, read-only instance storage at 2. A six-vertex instanced draw composites premultiplied linear text into the HDR scene. Whitespace need not produce visible pixels. `char_index` is not a UTF-8 byte index.

## Adding a LUX preset

Add a unique numeric ID/name/category to `assets/presets/text.json`, add the corresponding material branch to `assets/shaders/text_lux.wgsl`, and extend the schema preset bound and GPU acceptance test. Keep all materials in this one shader. The current catalog includes basic, 24K gold, anamorphic, diamond prism, velvet, mercury, spark and smoke. The frontend reads the JSON catalog directly. The text shader is embedded at build time; scene shader hot reload continues to use Part 05's existing transactional pipeline replacement.

## Verification

- `cargo check --workspace`
- `cargo test --workspace`
- `pnpm typecheck`
- `pnpm --dir apps/desktop exec playwright test --config playwright.text.config.js`

Text tests cover Vietnamese NFC/NFD shaping at 3840×2160, valid glyph IDs and cluster boundaries, malformed timestamps, offsets, round trips, Unicode indices and exact frame evaluation. The DX12 4K test checks visible text, preset differences, exclusive cue ends and identical output after seek/headless rendering. Set `TEXT_4K_CAPTURE` to a PNG path to retain a rendered test frame. This checks rendering and determinism; it is not a typographic golden-image comparison across all installed fonts. The timing test decodes a 12 fps MP4 and checks that only frames 3 through 8 contain text for a 250 to 750 ms cue. The existing short MP4 test now includes timed Vietnamese lyrics and beat-driven Loop with In/Out through the native NV12/FFmpeg path.

The isolated Playwright config accepts TEXT_TEST_PORT when port 1421 is occupied. A native WebView2 smoke run on Windows loaded two enhanced LRC cues, switched modes, imported Times New Roman, selected the 24K gold material and exported a two-second 1280 x 720 video. FFprobe reported 24 frames at 12 fps. Both Vietnamese cues were visually checked in decoded frames.

## Earlier docs reviewed

01: schema defaults, validation and commands updated. 02: no window/viewport contract change. 03: no audio ABI change. 04: no media API change. 05: native text subpass and precise frame timing updated. 06: saved font resolution and shared text export updated. 07: six-tab editor and undo behavior updated. 08: separate text material catalog and shader documented.

## Part 10 integration

Lyric edits use the same native undo journal and recovery snapshot as Inspector edits. `ai_pipeline::KaraokeSync::align` is an extension point taking the vocal envelope, hop duration and lyrics. The desktop still uses the text editor and LRC/SRT timings. No Vietnamese word aligner runs automatically. See [Part 10](10-inspector-ai-packaging.md).
