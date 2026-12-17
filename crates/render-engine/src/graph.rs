use std::collections::HashMap;

use project_schema::{AppError, BlendMode, Composition, LayerKind, MoodPalette, Project};

use crate::{
    dag,
    uniforms::{GlobalUniforms, TransformUniform},
};

/// Logical stages. Layer draws repeat in project order within their stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    Background,
    PreComp,
    Layer,
    BrightDownsample,
    BloomDownsample,
    BloomUpsample,
    PostFx,
    Output,
}
pub type Evaluator = fn(&str, f32, f32, f32) -> Result<f32, AppError>;
pub static EXPRESSION: std::sync::OnceLock<Evaluator> = std::sync::OnceLock::new();
impl FramePlan {
    pub fn parallax_offset(&self) -> [f32; 2] {
        let t = self.time_ms as f32 * 0.001;
        [0.042 * t.sin(), 0.018 * t.cos()]
    }
}
pub const PASS_GRAPH: [PassKind; 8] = [
    PassKind::Background,
    PassKind::PreComp,
    PassKind::Layer,
    PassKind::BrightDownsample,
    PassKind::BloomDownsample,
    PassKind::BloomUpsample,
    PassKind::PostFx,
    PassKind::Output,
];

/// The two reserved video slots follow composition time, independent of trimmed layers.
pub const LOOP_OVERLAY: &str = "loop-overlay";

/// Extents relative to the output frame. Both media passes use the real
/// render-target aspect (including portrait/FIT), not the source composition.
pub fn loop_extents(
    clip: &project_schema::LoopVideo,
    source: (u32, u32),
    target: (u32, u32),
) -> [f32; 2] {
    let ratio =
        (source.0 as f32 / source.1.max(1) as f32) / (target.0 as f32 / target.1.max(1) as f32);
    let inverse = ratio.recip();
    let [x, y] = match clip.fit {
        project_schema::VideoFit::Cover => [ratio.max(1.0), inverse.max(1.0)],
        project_schema::VideoFit::Contain => [ratio.min(1.0), inverse.min(1.0)],
        project_schema::VideoFit::Stretch => [1.0; 2],
    };
    [x * clip.scale, y * clip.scale]
}

/// The blend state applied to a layer draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerBlend {
    pub mode: BlendMode,
}

/// One layer draw of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerDraw {
    pub layer_id: String,
    pub start_ms: u32,
    pub source_id: Option<String>,
    pub composition_id: String,
    pub blend: LayerBlend,
    pub transform: TransformUniform,
    pub composition_size: (u32, u32),
    /// The pool slot holding the layer's source texture, if it has one.
    pub source_slot: Option<usize>,
    /// The layer's kind, which selects the shader branch.
    pub kind: LayerKind,
    /// The solid colour used by shape and adjustment layers.
    pub color: [f32; 4],
}

/// The frame plan computed before any GPU work happens.
///
/// Building the plan is pure: it depends only on the project, the playhead
/// position and the audio frame, so preview and export produce the same plan.
#[derive(Debug, Clone, PartialEq)]
pub struct FramePlan {
    pub lyric_document: project_schema::LyricDocument,
    /// Untimed, separately positioned text. Unlike the old title fallback
    /// these blocks remain visible even when karaoke cues are active.
    pub title_blocks: Vec<project_schema::TitleQuote>,
    pub title: String,
    pub title_layout: project_schema::TitleLayout,
    pub text_time_ms: f64,
    /// The time of the frame in milliseconds.
    pub time_ms: u32,
    /// The frame index at the composition's frame rate.
    pub frame_index: u32,
    /// The draws of the main composition, in order.
    pub draws: Vec<LayerDraw>,
    /// The pre-comp compositions that must be rendered, in dependency order.
    pub pre_comps: Vec<PreCompPlan>,
    /// The globals uploaded for this frame.
    pub globals: GlobalUniforms,
    pub scene_fx: Option<project_schema::SceneFx>,
    pub background_cover: bool,
    pub loop_background: Option<project_schema::LoopVideo>,
    pub loop_overlay: Option<project_schema::LoopVideo>,
    pub center_image: Option<project_schema::CenterImage>,
    /// Fast attack and exponential release, sampled from the immutable audio table.
    pub scene_pulse: f32,
    pub composition_progress: f32,
    /// Family (one-based), progress, angle and frequency for the active clip.
    pub transition: [f32; 4],
    pub transition_intensity: f32,
}

/// The plan for one pre-comp composition.
#[derive(Debug, Clone, PartialEq)]
pub struct PreCompPlan {
    pub composition_id: String,
    /// The pool slot the pre-comp result is written to.
    pub slot: usize,
    /// The draws inside the pre-comp.
    pub draws: Vec<LayerDraw>,
}

/// Evaluate an exact composition frame for both preview and headless rendering.
pub fn plan_frame(
    project: &Project,
    index: u32,
    audio: Option<&audio_engine::AudioFrameTable>,
) -> Result<FramePlan, AppError> {
    let main = dag::main_composition(project)?;
    let fps = main.frame_rate;
    if !fps.is_finite() || fps <= 0.0 {
        return Err(AppError::validation("invalid composition frame rate"));
    }
    let ms = index as f64 * 1000.0 / fps as f64;
    let audio = audio.filter(|_| project.audio_settings.enabled);
    let audio_frame = audio.and_then(|table| {
        table.frame((index as f64 * table.fps as f64 / fps as f64).floor() as usize)
    });
    let beat = audio_frame
        .map(|a| crate::uniforms::BeatMetrics {
            sub_bass: a.sub_bass,
            bass: a.bass,
            mid: a.mid,
            high: a.high,
            rms: a.rms,
            onset: a.beat_onset,
        })
        .unwrap_or_default();
    let mut globals = GlobalUniforms::for_frame(
        &project.mood_palette,
        index,
        ms as f32,
        main.width as f32 / main.height as f32,
        audio_frame.map(|a| a.bands.as_slice()),
        beat,
    );
    globals.time.delta_ms = 1000.0 / fps as f32;
    let mut plan = build_at(project, ms, globals)?;
    plan.frame_index = index;
    if plan
        .scene_fx
        .as_ref()
        .is_some_and(|fx| fx.visualizer.uses_pulse() || fx.stage_lights)
    {
        if let Some(table) = audio {
            plan.scene_pulse = pulse_at(table, ms);
        }
    }
    let stems = project
        .stems
        .as_ref()
        .filter(|d| Some(&d.source) == project.audio_settings.track.as_ref())
        .map(|d| d.path.as_str());
    for draw in plan
        .draws
        .iter_mut()
        .chain(plan.pre_comps.iter_mut().flat_map(|c| &mut c.draws))
    {
        let Some(layer) = project
            .compositions
            .iter()
            .find(|c| c.id == draw.composition_id)
            .and_then(|c| c.layers.iter().find(|l| l.id == draw.layer_id))
        else {
            continue;
        };
        for b in layer.audio_bindings.iter().filter(|b| b.enabled) {
            let signal = audio.map_or(0., |t| audio_engine::automation::envelope(t, b, ms, stems));
            let normalized = match (&b.expression, EXPRESSION.get()) {
                (Some(code), Some(eval)) => match eval(code, signal, beat.onset, ms as f32 / 1000.)
                {
                    Ok(v) => v,
                    Err(_) => continue,
                },
                (Some(_), None) => continue,
                _ => signal,
            }
            .clamp(0., 1.);
            let value = b.min + (b.max - b.min) * normalized;
            let apply = |base: f32| {
                if b.signal.is_none() {
                    base + b.amount * value
                } else {
                    base + (value - base) * b.amount.clamp(0., 1.)
                }
            };
            let t = &mut draw.transform;
            match b.parameter.as_str() {
                "opacity" => t.opacity = apply(t.opacity).clamp(0., 1.),
                "scale" => t.scale = [apply(t.scale[0]).clamp(0.001, 100.); 2],
                "height" => t.scale[1] = apply(t.scale[1]).max(0.001),
                "x" => t.translation[0] = apply(t.translation[0]),
                "y" => t.translation[1] = apply(t.translation[1]),
                "rotation" => t.rotation = apply(t.rotation.to_degrees()).to_radians(),
                _ => {}
            }
        }
    }
    Ok(plan)
}

/// Peak-hold with a 115 ms exponential release and a soft tail over 80 ms.
/// Read only prior audio frames; the result is independent of render order and FPS.
fn pulse_at(table: &audio_engine::AudioFrameTable, time_ms: f64) -> f32 {
    if table.fps == 0 {
        return 0.0;
    }
    let step = 1000.0 / f64::from(table.fps);
    let last = ((time_ms / step + 1e-9) as usize).min(table.frames.len().saturating_sub(1));
    let first = ((time_ms - 460.0).max(0.0) / step) as usize;
    if first > last {
        return 0.0;
    }
    (first..=last)
        .filter_map(|i| table.frame(i).map(|frame| (i, frame)))
        .map(|(i, frame)| {
            let age = (time_ms - i as f64 * step).max(0.0) as f32;
            let onset = frame.beat_onset.clamp(0.0, 1.0);
            let tail = ((460.0 - age) / 80.0).clamp(0.0, 1.0);
            onset * (-age / 115.0).exp() * tail
        })
        .fold(0.0, f32::max)
}

/// Build the frame plan for a project at a given time.
///
/// Layers are culled by `visible && start_ms <= t <= end_ms`, and the
/// pre-comp DAG is resolved so every pre-comp is rendered before the layer
/// that consumes it.
pub fn build_frame_plan(
    project: &Project,
    time_ms: u32,
    globals: GlobalUniforms,
) -> Result<FramePlan, AppError> {
    build_at(project, time_ms as f64, globals)
}
fn build_at(
    project: &Project,
    time_ms: f64,
    globals: GlobalUniforms,
) -> Result<FramePlan, AppError> {
    let main = dag::main_composition(project)?;
    let frame_index = frame_index_at(main, time_ms as u32);

    let order = dag::evaluate_comp_graph(project)?.evaluation_order;
    let mut needed = std::collections::HashSet::from([main.id.clone()]);
    for id in order.iter().rev() {
        if needed.contains(id) {
            let comp = project
                .compositions
                .iter()
                .find(|c| &c.id == id)
                .ok_or_else(|| AppError::validation("unknown composition"))?;
            needed.extend(
                dag::pre_comp_layer_sources(comp)
                    .into_iter()
                    .filter(|(layer, _)| active_at(layer, time_ms))
                    .map(|(_, id)| id.to_owned()),
            );
        }
    }
    let mut slots = HashMap::new();
    let mut pre_comps = Vec::new();
    for id in order
        .into_iter()
        .filter(|id| needed.contains(id) && *id != main.id)
    {
        let composition = project
            .compositions
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| AppError::validation("unknown composition"))?;
        let draws = draws_for(composition, time_ms, &slots, &project.mood_palette)?;
        let slot = pre_comps.len() + 1;
        slots.insert(id.clone(), slot);
        pre_comps.push(PreCompPlan {
            composition_id: id,
            slot,
            draws,
        });
    }
    let draws = draws_for(main, time_ms, &slots, &project.mood_palette)?;
    let active = project.transitions.iter().rev().find_map(|clip| {
        let style = clip.style?;
        (time_ms >= f64::from(clip.start_ms) && time_ms < f64::from(clip.end_ms)).then(|| {
            let progress =
                (time_ms - f64::from(clip.start_ms)) / f64::from(clip.end_ms - clip.start_ms);
            (
                [
                    style.family as u32 as f32 + 1.0,
                    progress as f32,
                    style.angle,
                    style.frequency,
                ],
                clip.intensity,
            )
        })
    });
    let (transition, transition_intensity) = active.unwrap_or_default();
    let meta = &project.quick_metadata;
    let mut title_blocks = Vec::new();
    if let Some(card) = meta.title_card.as_ref().filter(|card| card.enabled) {
        for (text, style) in [(&meta.song_title, &card.title), (&meta.artist_or_channel, &card.artist)]
            .into_iter()
            .chain(card.quotes.iter().map(|q| (&q.text, &q.style)))
        {
            if !text.trim().is_empty() {
                title_blocks.push(project_schema::TitleQuote {
                    text: text.clone(),
                    style: style.clone(),
                });
            }
        }
    }
    Ok(FramePlan {
        lyric_document: project_schema::LyricDocument {
            lines: project
                .lyric_document
                .lines
                .iter()
                .filter(|line| {
                    time_ms >= f64::from(line.start_ms) && time_ms < f64::from(line.end_ms)
                })
                .cloned()
                .collect(),
            source: None,
            source_format: project.lyric_document.source_format,
            settings: project.lyric_document.settings.clone(),
            animation: project.lyric_document.animation.clone(),
            text_material: project.lyric_document.text_material.clone(),
        },
        title_blocks,
        title: if meta.title_card.is_none() && project.lyric_document.lines.is_empty() {
            meta.song_title.clone()
        } else {
            String::new()
        },
        title_layout: meta.title_layout,
        text_time_ms: time_ms,
        scene_fx: project.scene_fx.clone(),
        background_cover: project.quick_metadata.background_cover,
        loop_background: meta.active_loop_background().cloned(),
        loop_overlay: meta.active_loop_overlay().cloned(),
        center_image: project.quick_metadata.center_image.clone(),
        scene_pulse: globals.beat.onset.clamp(0.0, 1.0),
        composition_progress: (time_ms / f64::from(main.duration_ms.max(1))).clamp(0.0, 1.0) as f32,
        transition,
        transition_intensity,
        time_ms: time_ms as u32,
        frame_index,
        draws,
        pre_comps,
        globals,
    })
}

fn frame_index_at(composition: &Composition, time_ms: u32) -> u32 {
    let fps = if composition.frame_rate.is_finite() && composition.frame_rate > 0.0 {
        composition.frame_rate
    } else {
        60.0
    };
    ((time_ms as f64) * fps as f64 / 1000.0).round() as u32
}

fn active_at(layer: &project_schema::Layer, time_ms: f64) -> bool {
    layer.visible && layer.start_ms as f64 <= time_ms && time_ms <= layer.end_ms as f64
}

/// Collect the draws of one composition.
fn draws_for(
    composition: &Composition,
    time_ms: f64,
    slots: &HashMap<String, usize>,
    palette: &MoodPalette,
) -> Result<Vec<LayerDraw>, AppError> {
    let mut draws = Vec::new();
    for layer in composition.layers.iter().filter(|l| active_at(l, time_ms)) {
        let source_slot = match layer.kind {
            LayerKind::PreComp => Some(
                *layer
                    .source_id
                    .as_ref()
                    .and_then(|id| slots.get(id))
                    .ok_or_else(|| AppError::validation("missing pre-comp source"))?,
            ),
            _ => None,
        };
        draws.push(LayerDraw {
            layer_id: layer.id.clone(),
            start_ms: layer.start_ms,
            source_id: layer.source_id.clone(),
            composition_id: composition.id.clone(),
            blend: LayerBlend {
                mode: layer.blend_mode,
            },
            composition_size: (composition.width, composition.height),
            transform: TransformUniform::from_schema(&layer.transform, layer.opacity),
            source_slot,
            kind: layer.kind,
            color: resolve_layer_color(palette, layer.kind),
        });
    }
    Ok(draws)
}

/// The colour a layer contributes, resolved against the project mood palette.
pub fn resolve_layer_color(palette: &MoodPalette, kind: LayerKind) -> [f32; 4] {
    match kind {
        LayerKind::Shape => crate::uniforms::srgb_hex_to_linear(&palette.accent),
        LayerKind::Text => crate::uniforms::srgb_hex_to_linear(&palette.text),
        LayerKind::Adjustment => crate::uniforms::srgb_hex_to_linear(&palette.glow),
        _ => [1.0, 1.0, 1.0, 1.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_schema::{Layer, Transform};

    fn scene_project() -> Project {
        let mut project = Project::default();
        let mut main = Composition::main("main", "Main Comp");
        main.width = 1920;
        main.height = 1080;
        main.frame_rate = 60.0;

        let mut pre = Composition::pre_comp("pre", "Pre Comp");
        pre.width = 1920;
        pre.height = 1080;
        let mut pre_layer = Layer::default();
        pre_layer.id = "pre-shape".to_owned();
        pre_layer.name = "Pre shape".to_owned();
        pre_layer.start_ms = 0;
        pre_layer.end_ms = 10_000;
        pre_layer.kind = LayerKind::Shape;
        pre.layers.push(pre_layer);

        let mut video = Layer::default();
        video.id = "video".to_owned();
        video.name = "Video".to_owned();
        video.start_ms = 0;
        video.end_ms = 10_000;
        video.kind = LayerKind::Video;

        let mut pre_comp_layer = Layer::default();
        pre_comp_layer.id = "pre-comp".to_owned();
        pre_comp_layer.name = "Pre Comp Layer".to_owned();
        pre_comp_layer.start_ms = 0;
        pre_comp_layer.end_ms = 10_000;
        pre_comp_layer.kind = LayerKind::PreComp;
        pre_comp_layer.source_id = Some("pre".to_owned());
        pre_comp_layer.blend_mode = BlendMode::Screen;

        main.layers = vec![video, pre_comp_layer];
        main.pre_composition_ids = vec!["pre".to_owned()];

        project.compositions = vec![main, pre];
        project.main_composition_id = "main".to_owned();
        project
    }

    #[test]
    fn loop_slots_survive_project_save_and_reveal_the_previous_photo_when_hidden(
    ) -> Result<(), AppError> {
        use project_schema::{LoopVideo, VideoFit};
        let mut project = Project::default();
        let photo = "builtin-scene://aurora-lake.webp";
        project.quick_metadata.background_media = Some(photo.to_owned());
        let old = project
            .to_json()?
            .replace("\"loopBackground\": null,", "")
            .replace("\"loopOverlay\": null,", "");
        assert_eq!(Project::from_json(&old)?, project);
        let clip = LoopVideo {
            source: "builtin-loop://aurora-drift.mp4".into(),
            enabled: true,
            fit: VideoFit::Cover,
            scale: 1.0,
            opacity: 0.75,
            blend_mode: BlendMode::Screen,
        };
        let landscape = (1920, 1080);
        let portrait = (1080, 1920);
        let cover = loop_extents(&clip, landscape, portrait);
        assert_eq!(cover[1], 1.);
        assert!((cover[0] - 256. / 81.).abs() < 0.0001);
        let contain = LoopVideo {
            fit: VideoFit::Contain,
            scale: 0.5,
            ..clip.clone()
        };
        let inset = loop_extents(&contain, landscape, portrait);
        assert_eq!(inset[0], 0.5);
        assert!((inset[1] - 0.5 * 81. / 256.).abs() < 0.0001);
        assert_eq!(
            loop_extents(
                &LoopVideo {
                    fit: VideoFit::Stretch,
                    ..clip.clone()
                },
                portrait,
                landscape
            ),
            [1.; 2]
        );
        project.quick_metadata.loop_background = Some(clip.clone());
        project.quick_metadata.loop_overlay = Some(contain.clone());
        let mut reloaded = Project::from_json(&project.to_json()?)?;
        assert_eq!(
            reloaded.quick_metadata.active_background_path(),
            Some(clip.source.as_str())
        );
        let plan = build_frame_plan(&reloaded, 10_000, GlobalUniforms::default())?;
        assert_eq!(plan.loop_background, Some(clip));
        assert_eq!(plan.loop_overlay, Some(contain));
        reloaded
            .quick_metadata
            .loop_background
            .as_mut()
            .unwrap()
            .enabled = false;
        reloaded
            .quick_metadata
            .loop_overlay
            .as_mut()
            .unwrap()
            .opacity = 0.;
        assert_eq!(
            reloaded.quick_metadata.active_background_path(),
            Some(photo)
        );
        let plan = build_frame_plan(&reloaded, 0, GlobalUniforms::default())?;
        assert!(plan.loop_background.is_none() && plan.loop_overlay.is_none());
        reloaded.quick_metadata.loop_overlay.as_mut().unwrap().scale = 0.;
        assert!(reloaded.validate().is_err());
        Ok(())
    }

    #[test]
    fn pass_graph_has_eight_ordered_passes() {
        assert_eq!(PASS_GRAPH.len(), 8);
        assert_eq!(PASS_GRAPH[0], PassKind::Background);
        assert_eq!(PASS_GRAPH[1], PassKind::PreComp);
        assert_eq!(PASS_GRAPH[6], PassKind::PostFx);
        assert_eq!(PASS_GRAPH[7], PassKind::Output);
    }

    #[test]
    fn frame_plan_orders_pre_comps_before_the_main_draws() -> Result<(), AppError> {
        let project = scene_project();
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.pre_comps.len(), 1);
        assert_eq!(plan.pre_comps[0].composition_id, "pre");
        assert_eq!(plan.draws.len(), 2);
        assert_eq!(plan.draws[1].kind, LayerKind::PreComp);
        assert_eq!(plan.draws[1].blend.mode, BlendMode::Screen);
        assert_eq!(plan.draws[1].source_slot, Some(1));
        Ok(())
    }

    #[test]
    fn timeline_culling_removes_out_of_range_layers() -> Result<(), AppError> {
        let mut project = scene_project();
        if let Some(main) = project
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "main")
        {
            main.layers[0].end_ms = 500;
        }
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.draws.len(), 1);
        assert_eq!(plan.draws[0].kind, LayerKind::PreComp);
        Ok(())
    }

    #[test]
    fn frame_index_follows_the_composition_frame_rate() -> Result<(), AppError> {
        let project = scene_project();
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.frame_index, 60);
        Ok(())
    }

    #[test]
    fn layer_transform_is_uploaded_with_the_layer_opacity() -> Result<(), AppError> {
        let mut project = scene_project();
        if let Some(main) = project
            .compositions
            .iter_mut()
            .find(|composition| composition.id == "main")
        {
            main.layers[0].opacity = 0.5;
            main.layers[0].transform = Transform {
                scale: 1.5,
                x: 10.0,
                y: 20.0,
                rotation: 0.0,
            };
        }
        let plan = build_frame_plan(&project, 1000, GlobalUniforms::default())?;
        assert_eq!(plan.draws[0].transform.opacity, 0.5);
        assert_eq!(plan.draws[0].transform.scale, [1.5, 1.5]);
        Ok(())
    }

    #[test]
    fn unknown_composition_is_reported() {
        let mut project = scene_project();
        project.main_composition_id = "missing".to_owned();
        let error = build_frame_plan(&project, 0, GlobalUniforms::default())
            .expect_err("unknown main composition");
        assert_eq!(error.code, "validation");
    }

    #[test]
    fn layer_colors_resolve_against_the_mood_palette() {
        let palette = MoodPalette::default();
        let accent = resolve_layer_color(&palette, LayerKind::Shape);
        assert!(accent[0] > 0.5 || accent[2] > 0.5);
    }
}
