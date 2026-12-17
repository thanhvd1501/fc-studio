use project_schema::{BlendMode, Composition, Layer, LayerKind, Project};
use render_engine::{
    graph::plan_frame, hotreload::ShaderWatcher, Background, FrameInputs, Media, RenderGraph,
};
use std::{error::Error, time::Duration};
use wgpu::*;

type TestResult = Result<(), Box<dyn Error>>;

fn scene() -> Project {
    let mut project = Project::default();
    let mut card = Composition::pre_comp("card", "Card");
    card.layers = vec![Layer {
        kind: LayerKind::Shape,
        end_ms: 1000,
        ..Default::default()
    }];
    let mut overlay = Layer {
        kind: LayerKind::PreComp,
        source_id: Some(card.id.clone()),
        blend_mode: BlendMode::Screen,
        end_ms: 1000,
        ..Default::default()
    };
    overlay.transform.scale = 0.5;
    project.compositions[0].layers = vec![overlay];
    project.compositions.push(card);
    project
}

fn mapped(device: &Device, buf: &Buffer) -> Result<Vec<u8>, Box<dyn Error>> {
    let (tx, rx) = std::sync::mpsc::channel();
    buf.slice(..).map_async(MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(Maintain::Wait);
    rx.recv()??;
    let data = buf.slice(..).get_mapped_range().to_vec();
    buf.unmap();
    Ok(data)
}

#[test]
fn embedded_shaders_parse_and_validate() -> TestResult {
    let sources = render_engine::shaders::ShaderProgram::ALL
        .into_iter()
        .map(render_engine::shaders::embedded_module_source)
        .chain([
            include_str!("../../../assets/shaders/particles.wgsl").to_owned(),
            include_str!("../../../assets/shaders/text_lux.wgsl").to_owned(),
        ]);
    for src in sources {
        let module = naga::front::wgsl::parse_str(&src).map_err(|e| e.emit_to_string(&src))?;
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)?;
    }
    Ok(())
}

#[test]
fn nv12_precomp_screen_bloom_and_rejected_save() -> TestResult {
    run(false)
}

#[test]
#[ignore = "requires a representative GPU with timestamp queries"]
fn gpu_4k_frame_budget() -> TestResult {
    run(true)
}

fn run(benchmark: bool) -> TestResult {
    let instance = Instance::new(&InstanceDescriptor {
        backends: if cfg!(windows) {
            Backends::DX12
        } else {
            Backends::PRIMARY
        },
        ..Default::default()
    });
    let Some(adapter) = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    })) else {
        if benchmark {
            return Err("no GPU adapter".into());
        }
        eprintln!("GPU integration test skipped: adapter unavailable");
        return Ok(());
    };
    let (device, queue) = pollster::block_on(adapter.request_device(
        &DeviceDescriptor {
            required_features: if benchmark {
                Features::TIMESTAMP_QUERY
            } else {
                Features::empty()
            },
            ..Default::default()
        },
        None,
    ))?;
    let (width, height) = if benchmark { (3840, 2160) } else { (64, 32) };
    let format = TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let video = media_decoder::Nv12Textures::new(&device, width, height)?;
    let luma = vec![80; (width * height) as usize];
    let chroma = vec![128; luma.len() / 2];
    video.upload(&queue, &luma, &chroma)?;
    let mut graph = RenderGraph::new(&device, &queue, width, height, format)?;
    let plan = plan_frame(&scene(), 0, None)?;
    let mut inputs = FrameInputs {
        background: Background::Media(Media::Video(&video)),
        ..Default::default()
    };
    inputs.fx.threshold = 0.1;
    inputs.fx.bloom = 1.0;
    if benchmark {
        let queries = device.create_query_set(&QuerySetDescriptor {
            label: None,
            ty: QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut times = Vec::new();
        for i in 0..25 {
            graph.render_with_timestamps(&plan, &inputs, &view, None, Some(&queries))?;
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
            encoder.copy_buffer_to_buffer(&resolve, 0, &read, 0, 16);
            queue.submit([encoder.finish()]);
            let bytes = mapped(&device, &read)?;
            let ticks = u64::from_le_bytes(bytes[8..].try_into()?)
                - u64::from_le_bytes(bytes[..8].try_into()?);
            if i >= 5 {
                times.push(ticks as f64 * queue.get_timestamp_period() as f64 / 1e6);
            }
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{}: 4K GPU median {:.3} ms, p95 {:.3} ms",
            adapter.get_info().name,
            times[10],
            times[18]
        );
        assert!(times[10] < 8.0, "4K GPU median exceeded 8 ms");
        return Ok(());
    }
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: (width * height * 4) as u64,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let pixels = || -> Result<Vec<u8>, Box<dyn Error>> {
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        mapped(&device, &read)
    };
    graph.render(&plan, &inputs, &view, None)?;
    let before = pixels()?;
    let center = ((height / 2 * width + width / 2) * 4) as usize;
    assert_ne!(&before[center..center + 3], &before[..3]);
    inputs.fx.bloom = 0.0;
    graph.render(&plan, &inputs, &view, None)?;
    assert_ne!(pixels()?, before);
    inputs.fx.bloom = 1.0;
    let mut normal = plan.clone();
    normal.draws[0].blend.mode = BlendMode::Normal;
    graph.render(&normal, &inputs, &view, None)?;
    assert_ne!(&pixels()?[center..center + 3], &before[center..center + 3]);
    video.upload(&queue, &vec![16; luma.len()], &chroma)?;
    graph.render(&plan, &inputs, &view, None)?;
    assert!(pixels()?[0] < before[0]);
    video.upload(&queue, &luma, &chroma)?;
    let dir = tempfile::tempdir()?;
    let particles = dir.path().join("particles.wgsl");
    std::fs::write(
        &particles,
        include_str!("../../../assets/shaders/particles.wgsl")
            .replace("@binding(1)", "@binding(2)"),
    )?;
    assert!(graph.reload([particles]).is_err());
    graph.render(&plan, &inputs, &view, None)?;
    assert_eq!(pixels()?, before);
    let watcher = ShaderWatcher::start(dir.path())?;
    let file = dir.path().join("output.wgsl");
    std::fs::write(&file, "// broken save\nfn !")?;
    let path = watcher
        .next_change(Duration::from_secs(5))
        .ok_or("save notification timed out")?;
    let error = graph.reload([path]).expect_err("invalid shader");
    assert!(
        error.message.contains("output.wgsl:2:"),
        "{}",
        error.message
    );
    graph.render(&plan, &inputs, &view, None)?;
    assert_eq!(pixels()?, before);
    std::fs::write(&file,"@fragment fn fs_main(in: FullscreenOut) -> @location(0) vec4<f32> {return vec4<f32>(0.0,1.0,0.0,1.0);}")?;
    graph.reload([file])?;
    graph.render(&plan, &inputs, &view, None)?;
    assert_eq!(&pixels()?[..4], &[0, 255, 0, 255]);
    Ok(())
}

#[test]
fn vietnamese_text_4k_preview_export_and_seek() -> TestResult {
    let instance = Instance::new(&InstanceDescriptor {
        backends: if cfg!(windows) {
            Backends::DX12
        } else {
            Backends::PRIMARY
        },
        ..Default::default()
    });
    let Some(adapter) =
        pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
    else {
        return Err("4K text acceptance requires GPU".into());
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None))?;
    let width = 3840;
    let height = 2160;
    let target = device.create_texture(&TextureDescriptor {
        label: Some("4K text acceptance"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(width * height * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let pixels = || -> Result<Vec<u8>, Box<dyn Error>> {
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        mapped(&device, &read)
    };
    let mut project = Project::default();
    project.quick_metadata.song_title.clear();
    project.compositions[0].width = width;
    project.compositions[0].height = height;
    project.compositions[0].frame_rate = 60.;
    project.lyric_document=text_karaoke::parser::parse("[00:01.000]<00:01.000>những <00:01.500>ánh sáng lấp lánh<00:03.000>\n[00:04.000]<00:04.000>người dệt<00:05.000>",project_schema::LyricFormat::EnhancedLrc)?;
    project.lyric_document.text_material.font_size_px = 128.;
    project.lyric_document.settings.preset = 1;
    let mut graph = RenderGraph::new(
        &device,
        &queue,
        width,
        height,
        TextureFormat::Rgba8UnormSrgb,
    )?;
    let inputs = FrameInputs::default();
    graph.render(&plan_frame(&project, 59, None)?, &inputs, &view, None)?;
    let empty = pixels()?;
    let plan = plan_frame(&project, 120, None)?;
    graph.render(&plan, &inputs, &view, None)?;
    let first = pixels()?;
    if let Ok(path) = std::env::var("TEXT_4K_CAPTURE") {
        image::save_buffer(path, &first, width, height, image::ColorType::Rgba8)?;
    }
    assert!(
        first
            .chunks_exact(4)
            .zip(empty.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count()
            > 1000,
        "Vietnamese glyphs absent"
    );
    graph.render(&plan_frame(&project, 260, None)?, &inputs, &view, None)?;
    assert_ne!(pixels()?, first);
    graph.render_hdr(&plan, &inputs)?;
    graph.render(&plan, &inputs, &view, None)?;
    assert_eq!(
        pixels()?,
        first,
        "seek/export changed deterministic glyph output"
    );
    #[cfg(windows)]
    {
        // A missing font file from another machine must not blank the whole
        // frame. Only the family changes between these two paused frames.
        let mut changed = plan.clone();
        changed.lyric_document.settings.font_files = vec!["missing-font-for-test.ttf".into()];
        changed.lyric_document.text_material.font_family = "Times New Roman".into();
        graph.render(&changed, &inputs, &view, None)?;
        let serif = pixels()?;
        changed.lyric_document.text_material.font_family = "Arial".into();
        graph.render(&changed, &inputs, &view, None)?;
        assert!(pixels()? != serif, "selecting a different font had no effect");
        changed.lyric_document.text_material.font_family = "Times New Roman".into();
        graph.render_hdr(&changed, &inputs)?;
        graph.render(&changed, &inputs, &view, None)?;
        assert!(pixels()? == serif, "font switching left stale glyphs");
    }
    graph.render(&plan_frame(&project, 180, None)?, &inputs, &view, None)?;
    assert_eq!(pixels()?, empty, "cue end must be exclusive");
    for preset in 2..=7 {
        project.lyric_document.settings.preset = preset;
        graph.render(&plan_frame(&project, 120, None)?, &inputs, &view, None)?;
        assert_ne!(pixels()?, first, "preset should alter material");
    }

    // The static title must show at t=0, without borrowing the cue's fade,
    // and coexist with Vietnamese karaoke in the same coverage atlas.
    use project_schema::{TitleAlign, TitleCard, TitleQuote, TitleStyle};
    let style = |y, w, h, size, weight, color: &str, font: &str| TitleStyle {
        x: 50., y, width: w, height: h, font_size_px: size, weight,
        font_family: font.into(), color: color.into(), align: TitleAlign::Center,
    };
    project.quick_metadata.song_title = "Biển đêm".into();
    project.quick_metadata.artist_or_channel = "Khuê Anh".into();
    project.quick_metadata.title_card = Some(TitleCard {
        enabled: true,
        template_id: "lotus".into(),
        title: style(48.3, 21., 9., 61., 700, "#F1FCFF", "Segoe UI"),
        artist: style(40.9, 18., 5., 33., 600, "#95EBF5", "Segoe UI"),
        quotes: vec![TitleQuote {
            text: "Để sóng hát thay lời".into(),
            style: style(57.4, 20., 8., 32., 400, "#D9EDFF", "Georgia"),
        }],
    });
    let plan = plan_frame(&project, 0, None)?;
    assert_eq!(plan.title_blocks.len(), 3);
    assert!(plan.title.is_empty());
    let ink = |image: &[u8], x: u32, y: u32| {
        let mut count = 0;
        for row in height * (y - 3) / 100..height * (y + 3) / 100 {
            for col in width * (x - 10) / 100..width * (x + 10) / 100 {
                let offset = ((row * width + col) * 4) as usize;
                count += usize::from(image[offset + 1].saturating_sub(empty[offset + 1]) > 70);
            }
        }
        count
    };
    graph.render(&plan, &inputs, &view, None)?;
    let card = pixels()?;
    for y in [41, 48, 57] {
        assert!(ink(&card, 50, y) > 300, "missing title block y={y}");
    }
    let mut moved = plan.clone();
    moved.title_blocks[0].style.x = 80.;
    graph.render(&moved, &inputs, &view, None)?;
    let changed = pixels()?;
    assert_eq!(ink(&changed, 50, 48), 0);
    assert!(ink(&changed, 80, 48) > 300);
    assert_eq!(ink(&changed, 50, 41), ink(&card, 50, 41));
    drop(changed);
    graph.render(&plan, &inputs, &view, None)?;
    assert!(pixels()? == card, "dragging back should restore the same pixels");
    let timed = plan_frame(&project, 120, None)?;
    graph.render_hdr(&timed, &inputs)?;
    graph.render(&timed, &inputs, &view, None)?;
    let both = pixels()?;
    assert!(ink(&both, 50, 48) > 300 && ink(&both, 50, 79) > 300);
    drop(both);
    if let Ok(path) = std::env::var("TITLE_CARD_CAPTURE") {
        project.scene_fx = pulse_project(project_schema::Visualizer::FrostLotus).scene_fx;
        project.mood_palette.background = "#101d28".into();
        project.mood_palette.primary = "#a6dafa".into();
        project.mood_palette.secondary = "#4f798a".into();
        project.mood_palette.accent = "#e3f6af".into();
        project.mood_palette.glow = "#80deff".into();
        graph.render(&plan_frame(&project, 0, None)?, &inputs, &view, None)?;
        image::save_buffer(path, &pixels()?, width, height, image::ColorType::Rgba8)?;
    }
    Ok(())
}

const STUDIO_SPECTRA: [project_schema::Visualizer; 10] = {
    use project_schema::Visualizer::*;
    [
        OrbitRelay,
        IrisWeave,
        CapsuleRail,
        MirrorSteps,
        SatinDelta,
        PhaseScope,
        NovaDust,
        PhotonMesh,
        StudioFive,
        QuietWings,
    ]
};

const RHYTHM_VISUALIZERS: [project_schema::Visualizer; 15] = {
    use project_schema::Visualizer::*;
    [
        FrostLotus,
        SkylineFm,
        DuneEcho,
        EclipseTransit,
        JadeCascade,
        TidalHelix,
        VoltageGate,
        StereoDrift,
        PolarCompass,
        VioletVortex,
        SynthwaveHighway,
        CrystalForest,
        NeonMonoliths,
        VolcanicResonance,
        CelestialIslands,
    ]
};

fn pulse_project(visualizer: project_schema::Visualizer) -> Project {
    let mut project = Project::default();
    project.quick_metadata.song_title.clear();
    project.compositions[0].width = 256;
    project.compositions[0].height = 144;
    project.compositions[0].frame_rate = 60.0;
    project.compositions[0].duration_ms = 2000;
    project.scene_fx = Some(project_schema::SceneFx {
        preset: "test".into(),
        visualizer,
        particles: None,
        atmosphere: None,
        stage_lights: false,
        wind: 0.0,
        position: [0.0, 0.0],
        scale: 1.0,
        opacity: 0.84,
        bars: 144,
        kick: 0.72,
        pan: 0.0,
        zoom: 0.0,
    });
    project
}

fn pulse_audio() -> audio_engine::AudioFrameTable {
    let frames = (0..90)
        .map(|i| {
            let active = i == 12;
            audio_engine::AudioFrame {
                frame_index: i,
                bands: (0..256)
                    .map(|j| if active { (j * 13 % 17) as f32 / 16.0 } else { 0.0 })
                    .collect(),
                sub_bass: if active { 0.8 } else { 0.0 },
                bass: if active { 0.9 } else { 0.0 },
                mid: 0.0,
                high: 0.0,
                rms: 0.0,
                beat_onset: if active { 1.0 } else { 0.0 },
            }
        })
        .collect();
    audio_engine::AudioFrameTable { fps: 60, sample_rate: 48_000, fft_size: 2048, band_count: 256, frames }
}

#[test]
fn ecg_envelope_has_quick_attack_and_smooth_seek_independent_release() -> TestResult {
    let mut project = pulse_project(project_schema::Visualizer::EcgRing);
    let audio = pulse_audio();
    let sample = |frame| -> Result<f32, Box<dyn Error>> {
        Ok(plan_frame(&project, frame, Some(&audio))?.scene_pulse)
    };
    let release = sample(18)?;
    assert_eq!(sample(11)?, 0.0, "no anticipation before the beat");
    assert!(sample(12)? > 0.99, "immediate attack");
    assert!(release > 0.3 && release < 0.8, "use a gradual falloff");
    assert!(sample(27)? > 0.0 && sample(27)? < release);
    assert_eq!(sample(42)?, 0.0, "release should settle to zero");
    assert_eq!(sample(18)?, release, "seeking must reproduce the envelope");
    project.compositions[0].frame_rate = 30.0;
    assert_eq!(plan_frame(&project, 9, Some(&audio))?.scene_pulse, release);
    Ok(())
}

// Two chords in different registers, measured by the same FFT as the app.
// Strip the scalar meters so only the spectrum can change the output.
fn register_change() -> Result<audio_engine::AudioFrameTable, Box<dyn Error>> {
    let mut stereo = Vec::new();
    for i in 0..72_000 {
        let phase = std::f32::consts::TAU * i as f32 / 48_000.0;
        let frequencies = if i < 32_000 { [94., 186., 381.] } else { [1210., 3600., 6680.] };
        let value = frequencies.iter().map(|hz| (phase * hz).sin() * 0.23).sum::<f32>();
        stereo.extend([value, value]);
    }
    let mut table = audio_engine::AudioFrameTable::compute(&audio_engine::AudioBuffer::new(stereo)?)?;
    for frame in &mut table.frames {
        frame.bass = 0.0;
        frame.sub_bass = 0.0;
        frame.mid = 0.0;
        frame.high = 0.0;
        frame.rms = 0.0;
        frame.beat_onset = 0.0;
    }
    Ok(table)
}

// Measure the four R deflections from real rendered pixels.
fn ecg_peak_heights(
    pixels: &[u8],
    background: &[u8],
    width: u32,
    height: u32,
    circular: bool,
) -> [f32; 4] {
    let mut peaks = [0.0_f32; 4];
    // Wide enough to allow subtle shape variation, narrow enough to exclude Q/S.
    let centers = [0.365, 0.535, 0.428, 0.510];
    for (index, (rgb, base)) in pixels.chunks_exact(4).zip(background.chunks_exact(4)).enumerate() {
        if !rgb[..3].iter().zip(&base[..3]).any(|(a, b)| a.saturating_sub(*b) > 45) {
            continue;
        }
        let x = (index % width as usize) as f32 + 0.5 - width as f32 * 0.5;
        let y = (index / width as usize) as f32 + 0.5 - height as f32 * 0.5;
        let (phase, rise) = if circular {
            (
                4.0 * (y.atan2(x) / std::f32::consts::TAU + 0.5),
                x.hypot(y) - 0.238 * height as f32,
            )
        } else {
            (4.0 * (0.5 + x / (0.92 * width as f32)), -y)
        };
        for (i, peak) in peaks.iter_mut().enumerate() {
            if (phase - (i as f32 + centers[i])).abs() < 0.08 {
                *peak = peak.max(rise);
            }
        }
    }
    peaks
}

#[test]
fn pulse_visualizers_render_distinct_audio_reactive_frames_on_gpu() -> TestResult {
    use project_schema::Visualizer::*;
    let instance = Instance::new(&InstanceDescriptor {
        backends: if cfg!(windows) { Backends::DX12 } else { Backends::PRIMARY },
        ..Default::default()
    });
    let Some(adapter) = pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default())) else {
        eprintln!("Pulse GPU render skipped: adapter unavailable");
        return Ok(());
    };
    eprintln!("Pulse visualizers on {} ({:?})", adapter.get_info().name, adapter.get_info().backend);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None))?;
    let (width, height) = (256, 144);
    let format = TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&TextureDescriptor {
        label: Some("pulse test output"),
        size: Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(width * height * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let pixels = || -> Result<Vec<u8>, Box<dyn Error>> {
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        mapped(&device, &read)
    };
    let mut graph = RenderGraph::new(&device, &queue, width, height, format)?;
    let audio = pulse_audio();
    let mut inputs = FrameInputs::default();
    inputs.fx.bloom = 0.0;
    let mut render = |p: &Project, frame, input_audio| -> Result<Vec<u8>, Box<dyn Error>> {
        graph.render(&plan_frame(p, frame, input_audio)?, &inputs, &view, None)?;
        pixels()
    };
    let mut samples = Vec::new();
    let mut only_spectrum = pulse_audio();
    let hit_frame = &mut only_spectrum.frames[12];
    hit_frame.bass = 0.0;
    hit_frame.sub_bass = 0.0;
    hit_frame.beat_onset = 0.0;
    let held = hit_frame.bands.clone();
    for frame in &mut only_spectrum.frames[13..] {
        frame.bands.clone_from(&held);
    }
    let mut accents = only_spectrum.clone();
    for (i, band) in accents.frames[12].bands.iter_mut().enumerate() {
        *band = [1.0, 0.21, 0.78, 0.31][i / 64];
    }
    let mut reversed = accents.clone();
    reversed.frames[12].bands.reverse();
    // A deliberately severe treble/bass mismatch at the angular wrap. This
    // exercises the renderer rather than comparing two Rust approximations.
    let mut seam_audio = only_spectrum.clone();
    for (i, band) in seam_audio.frames[12].bands.iter_mut().enumerate() {
        *band = if i >= 224 { 1.0 } else { 0.0 };
    }
    let chords = register_change()?;
    let existing = [
        EcgRing, EcgLine, RadialSpikes, DualMirrorWave, OrbitPulseRing, NeonCrown, PrismHud,
        RadialBars, SilkOscilloscope, DotMatrix3d, LiquidWave, VinylVu,
    ];
    for style in existing.into_iter().chain(RHYTHM_VISUALIZERS).chain(STUDIO_SPECTRA) {
        let p = pulse_project(style);
        let quiet = render(&p, 12, None)?;
        let hit = render(&p, 12, Some(&audio))?;
        assert_ne!(hit, quiet, "{style:?} didn't react to audio");
        assert!(samples.iter().all(|v| v != &hit), "{style:?} rendered the same image as another style");
        let mut hidden = p.clone();
        hidden.scene_fx.as_mut().unwrap().opacity = 0.0;
        hidden.scene_fx.as_mut().unwrap().kick = 0.0;
        let invisible = render(&hidden, 12, Some(&audio))?;
        hidden.scene_fx = None;
        let background = render(&hidden, 12, Some(&audio))?;
        assert_eq!(invisible, background, "{style:?} ignored opacity");
        if matches!(style, FrostLotus | RadialBars) {
            let mut closed = p.clone();
            let fx = closed.scene_fx.as_mut().unwrap();
            fx.kick = 0.0;
            // Match the preview's near-unit scale and leave the playhead,
            // camera and atmosphere out of this pixel comparison.
            fx.scale = 0.98;
            let scene = render(&closed, 12, Some(&seam_audio))?;
            let clear = render(&hidden, 12, Some(&seam_audio))?;
            let outer = |y: u32| {
                (width / 4..width / 2)
                    .find(|x| {
                        let index = ((y * width + x) * 4) as usize;
                        scene[index..index + 3].iter().zip(&clear[index..index + 3])
                            .any(|(lit, base)| lit.saturating_sub(*base) > 90)
                    })
            };
            for offset in 0..2 {
                let above = outer(height / 2 - 1 - offset);
                let below = outer(height / 2 + offset);
                assert!(
                    above.zip(below).is_some_and(|(a, b)| a.abs_diff(b) <= 3),
                    "{style:?} has open or misaligned edges at 9 o'clock: {above:?} vs. {below:?}",
                );
            }
            if style == FrostLotus {
                assert!(
                    (height / 2 - 18..=height / 2 + 18).all(|y| outer(y).is_some()),
                    "FrostLotus outline has a hole along the left petal",
                );
            }
        }
        if matches!(style, EcgLine | EcgRing) {
            let mut measure = |signal| -> Result<[f32; 4], Box<dyn Error>> {
                let image = render(&p, 12, signal)?;
                let clear = render(&hidden, 12, signal)?;
                Ok(ecg_peak_heights(&image, &clear, width, height, style == EcgRing))
            };
            let neutral = measure(None)?;
            let peaks = measure(Some(&accents))?;
            let swapped = measure(Some(&reversed))?;
            eprintln!("{style:?} peak heights: silent {neutral:?}, active {peaks:?}, swapped {swapped:?}");
            assert!(neutral.iter().all(|&h| h < 3.0), "{style:?} pulsed in silence");
            assert!(
                peaks.iter().chain(&swapped).all(|&h| h < height as f32 * 0.30),
                "{style:?} drew a streak past the end of a spike"
            );
            assert!(peaks[0] > peaks[1] + 4.0, "{style:?} missing low-band contrast: {peaks:?}");
            assert!(swapped[1] > swapped[0] + 2.0, "{style:?} repeated its peak pattern: {swapped:?}");
        }
        assert!(hit.chunks_exact(4).zip(background.chunks_exact(4)).filter(|(a,b)| a != b).count() > 100);
        {
            // Isolate visualizer motion: neither camera shake nor the audio-
            // driven background gradient can account for these differences.
            let mut isolated = p.clone();
            isolated.scene_fx.as_mut().unwrap().kick = 0.0;
            isolated.mood_palette.secondary = isolated.mood_palette.background.clone();
            let silent = render(&isolated, 12, None)?;
            let frequencies = render(&isolated, 12, Some(&only_spectrum))?;
            assert!(silent != frequencies, "{style:?} ignored changes in frequency");
            assert!(silent == render(&isolated, 65, None)?, "{style:?} animated in silence");
            assert!(
                frequencies == render(&isolated, 65, Some(&only_spectrum))?,
                "{style:?} cycled despite a held spectrum"
            );
            let low = render(&isolated, 16, Some(&chords))?;
            let high = render(&isolated, 55, Some(&chords))?;
            let changed = low
                .chunks_exact(4)
                .zip(high.chunks_exact(4))
                .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(l, h)| l.abs_diff(*h) > 8))
                .count();
            assert!(changed > 40, "{style:?}: switching registers only changed {changed} pixels");
            assert_ne!(
                render(&isolated, 18, Some(&audio))?,
                render(&isolated, 18, None)?,
                "{style:?} has no beat release"
            );
            assert_eq!(
                render(&isolated, 42, Some(&audio))?,
                render(&isolated, 42, None)?,
                "{style:?} never settles"
            );
        }
        for tweak in 0..6 {
            let mut changed = p.clone();
            let fx = changed.scene_fx.as_mut().unwrap();
            match tweak {
                0 => fx.position = [0.12, 0.10],
                1 => fx.scale = 0.74,
                2 => fx.kick = 0.0,
                3 => fx.pan = 0.55,
                4 => fx.zoom = 0.60,
                _ => fx.bars = 128,
            }
            assert!(render(&changed, 12, Some(&audio))? != hit, "{style:?} setting {tweak} had no effect");
        }
        assert_eq!(render(&p, 12, Some(&audio))?, hit, "{style:?} changed on a seek");
        samples.push(hit);
    }
    // Isolate the stage pass from rings, camera and particles. Lights should
    // work on a legacy style as well, and respect the same seekable envelope.
    let mut stage = pulse_project(RadialBars);
    let fx = stage.scene_fx.as_mut().unwrap();
    fx.opacity = 0.0;
    fx.kick = 0.0;
    let off = render(&stage, 12, None)?;
    stage.scene_fx.as_mut().unwrap().stage_lights = true;
    let on = render(&stage, 12, None)?;
    assert_ne!(on, off, "the stage layer must not be tied to visualizer opacity");
    assert_ne!(on, render(&stage, 36, None)?, "beams should sweep over time");
    assert!(plan_frame(&stage, 18, Some(&audio))?.scene_pulse > 0.3);
    let lit = render(&stage, 12, Some(&audio))?;
    assert_ne!(lit, on, "beams should react to audio");
    assert_eq!(lit, render(&stage, 12, Some(&audio))?, "beams drifted after seek");
    let middle = ((height / 2 * width + width / 2) * 4) as usize;
    assert_eq!(&on[middle..middle+4], &off[middle..middle+4], "light crossed the title");

    // Use a static, dark plate and no other FX, so every changed pixel is air.
    use project_schema::Atmosphere::*;
    let modes = [
        SilkCurtain, SunShafts, LunarHalo, LensBokeh, Nebula, WaterCaustics,
        VelvetDunes, AnamorphicFlare,
    ];
    let mut air = stage.clone();
    air.scene_fx.as_mut().unwrap().stage_lights = false;
    air.mood_palette.background = "#080d19".into();
    air.mood_palette.secondary = "#975cff".into();
    air.mood_palette.primary = "#23edda".into();
    air.mood_palette.glow = "#23edda".into();
    air.mood_palette.accent = "#ff4caa".into();
    let clear = render(&air, 65, None)?;
    let mut atmospheres = Vec::new();
    for mode in modes {
        air.scene_fx.as_mut().unwrap().atmosphere = Some(mode);
        let shot = render(&air, 65, None)?;
        let changed = shot.chunks_exact(4).zip(clear.chunks_exact(4))
            .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > 5))
            .count();
        eprintln!("Atmosphere {mode:?}: {changed} visible pixels");
        assert!(changed > 180, "{mode:?} too faint");
        assert!(atmospheres.iter().all(|frame| frame != &shot), "{mode:?} duplicated another mode");
        assert_eq!(&shot[middle..middle+4], &clear[middle..middle+4], "{mode:?} covered title");
        assert!(shot != render(&air, 15, None)?, "{mode:?} is static");
        let mut windy = air.clone();
        windy.scene_fx.as_mut().unwrap().wind = 1.;
        assert!(shot != render(&windy, 65, None)?, "{mode:?} ignored wind");
        let mut warm = air.clone();
        warm.mood_palette.primary = "#ffc46b".into();
        warm.mood_palette.glow = "#ffb857".into();
        warm.mood_palette.accent = "#fff0a6".into();
        assert!(shot != render(&warm, 65, None)?, "{mode:?} ignored mood");
        assert!(shot == render(&air, 65, None)?, "{mode:?} drifted on seek");
        atmospheres.push(shot);
    }
    if let Some(path) = std::env::var_os("FC_ATMOSPHERE_CAPTURE") {
        let mut sheet = image::RgbaImage::new(width * 2, height * 4);
        for (index, data) in atmospheres.into_iter().enumerate() {
            let frame = image::RgbaImage::from_raw(width, height, data).ok_or("bad frame")?;
            let left = i64::from(width) * (index as i64 % 2);
            let top = i64::from(height) * (index as i64 / 2);
            image::imageops::replace(&mut sheet, &frame, left, top);
        }
        sheet.save(path)?;
    }
    for mode in modes {
        air.scene_fx.as_mut().unwrap().atmosphere = Some(mode);
        graph.render_hdr(&plan_frame(&air, 65, None)?, &inputs)?;
    }
    for style in [NeonCrown, PrismHud].into_iter().chain(RHYTHM_VISUALIZERS) {
        let mut p = pulse_project(style);
        p.scene_fx.as_mut().unwrap().stage_lights = true;
        let plan = plan_frame(&p, 12, Some(&audio))?;
        graph.render_hdr(&plan, &inputs)?;
    }
    let project = pulse_project(EcgRing);
    graph.render_hdr(&plan_frame(&project, 12, Some(&audio))?, &inputs)?;
    graph.render(&plan_frame(&project, 12, Some(&audio))?, &inputs, &view, None)?;
    assert_eq!(pixels()?, samples[0], "HDR pass changed deterministic preview");

    // Reuse this device and pipeline. Small portrait HDR is standard CI;
    // high-resolution smoke runs are opt-in, independent of the FPS benchmark.
    let mut sizes = vec![(144, 256)];
    if std::env::var_os("FC_STUDIO_HIRES").is_some() {
        sizes.extend([(1920, 1080), (1080, 1920), (3840, 2160)]);
    }
    for (w, h) in sizes {
        graph.resize(w, h)?;
        for style in STUDIO_SPECTRA {
            let mut project = pulse_project(style);
            project.compositions[0].width = w;
            project.compositions[0].height = h;
            graph.render_hdr(&plan_frame(&project, 12, Some(&audio))?, &inputs)?;
            device.poll(Maintain::Wait);
        }
        eprintln!("Studio spectrum HDR: {} styles at {w}x{h}", STUDIO_SPECTRA.len());
    }
    Ok(())
}


#[test]
fn independent_scene_images_crop_masks_and_render_on_gpu() -> TestResult {
    use project_schema::{CenterImage, CenterImageShape};
    let instance = Instance::new(&InstanceDescriptor {
        backends: if cfg!(windows) { Backends::DX12 } else { Backends::PRIMARY },
        ..Default::default()
    });
    let Some(adapter) = pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
    else {
        eprintln!("Scene-image GPU test skipped: no adapter");
        return Ok(());
    };
    eprintln!("Scene images on {} ({:?})", adapter.get_info().name, adapter.get_info().backend);
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None))?;
    let format = TextureFormat::Rgba8UnormSrgb;
    let (width, height) = (256, 144);
    let output = device.create_texture(&TextureDescriptor {
        size: Extent3d { width, height, depth_or_array_layers: 1 },
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        format,
        label: Some("scene-image test output"),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        view_formats: &[],
    });
    let view = output.create_view(&Default::default());
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(width * height * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    // The middle half is green or blue, and the edges are red. Covering the
    // target with these wide images should crop out the red edges.
    let stripe = |h, center: [u8; 4]| {
        let size = Extent3d { width: 64, height: h, depth_or_array_layers: 1 };
        let tex = device.create_texture(&TextureDescriptor {
            label: Some("diagnostic wide photo"),
            size,
            format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            dimension: TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            view_formats: &[],
        });
        let bytes: Vec<_> = (0..64*h)
            .flat_map(|i| if (16..48).contains(&(i % 64)) { center } else { [245, 15, 25, 255] })
            .collect();
        queue.write_texture(
            tex.as_image_copy(),
            &bytes,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: None },
            size,
        );
        tex.create_view(&Default::default())
    };
    let back = stripe(16, [15, 245, 25, 255]);
    let inset = stripe(32, [15, 25, 245, 255]);
    let mut inputs=FrameInputs {background: Background::Media(Media::Image(&back)), center_image: Some(&inset), ..Default::default()};
    inputs.fx.bloom = 0.0;

    let mut project = Project::default();
    project.compositions[0].width = width;
    project.compositions[0].height = height;
    let mut graph = RenderGraph::new(&device, &queue, width, height, format)?;
    let mut render = |p: &Project| -> Result<Vec<u8>, Box<dyn Error>> {
        graph.render(&plan_frame(p, 0, None)?, &inputs, &view, None)?;
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            output.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
            },
            output.size(),
        );
        queue.submit([encoder.finish()]);
        mapped(&device, &read)
    };
    let dominant = |image: &[u8], x, y| -> usize {
        let idx = ((y * width + x) * 4) as usize;
        (0..3).max_by_key(|&c| image[idx+c]).unwrap()
    };
    let legacy = render(&project)?;
    assert_eq!(dominant(&legacy, 5, 50), 0, "legacy still stretch remains unchanged");
    project.quick_metadata.background_cover = true;
    let cover = render(&project)?;
    assert_eq!(dominant(&cover, 5, 50), 1, "wide background edges were not cropped");
    assert_eq!(dominant(&cover, 128, 72), 1, "no unsolicited tile");

    project.quick_metadata.center_image = Some(CenterImage {
        source: "test.webp".into(),
        shape: CenterImageShape::Square,
        size_percent: 58,
    });
    let square = render(&project)?;
    assert_eq!(dominant(&square, 128, 72), 2, "the independent tile displays over the main background");
    assert_eq!(dominant(&square, 88, 72), 2, "tile photo should use cover, not stretch");
    assert_eq!(dominant(&square, 168, 111), 2, "square retains visible corners");
    assert_eq!(dominant(&square, 5, 50), 1, "outside of tile remains the main background");

    project.quick_metadata.center_image.as_mut().unwrap().shape = CenterImageShape::RoundedSquare;
    let rounded = render(&project)?;
    assert_eq!(dominant(&rounded, 168, 111), 1, "rounded square trims the corners");
    assert_eq!(dominant(&rounded, 162, 104), 2, "rounded square retains more surface than a circle");

    project.quick_metadata.center_image.as_mut().unwrap().shape = CenterImageShape::Circle;
    let circle = render(&project)?;
    assert_eq!(dominant(&circle, 162, 104), 1, "circle excludes square corners at equal width");
    assert_eq!(dominant(&circle, 128, 72), 2);

    project.quick_metadata.center_image.as_mut().unwrap().size_percent = 20;
    let small = render(&project)?;
    assert_eq!(dominant(&small, 128, 72), 2, "shrunk tile remains centered");
    assert_eq!(dominant(&small, 150, 72), 1, "newly exposed background");
    project.quick_metadata.center_image.as_mut().unwrap().size_percent = 86;
    let large = render(&project)?;
    assert_eq!(dominant(&large, 180, 72), 2, "enlarged tile");
    assert_eq!(dominant(&large, 200, 72), 1, "background still visible");

    for style in [project_schema::Visualizer::NeonCrown, project_schema::Visualizer::PrismHud] {
        project.scene_fx = pulse_project(style).scene_fx;
        project.scene_fx.as_mut().unwrap().stage_lights = true;
        let neon = render(&project)?;
        assert_ne!(neon, large);
        for y in 72..=131 {
            let offset = ((y * width + 128) * 4) as usize;
            assert_eq!(&neon[offset..offset+4], &large[offset..offset+4], "{style:?} obscures tile");
        }
    }
    project.scene_fx = None;
    project.quick_metadata.center_image = None;
    assert_eq!(render(&project)?, cover, "clearing the tile must restore the full background only");
    Ok(())
}
