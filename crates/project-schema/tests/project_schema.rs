use project_schema::{
    AspectRatio, AudioSettings, BlendMode, CommandStack, CompositionRole, EqApplicationMode,
    ExportConfig, LayerKind, LyricAnimation, LyricFormat, Project, Resolution, TitleLayout,
    TransitionKind, VideoCodec,
};

fn fixture() -> String {
    let bytes = include_bytes!("fixtures/full-project.mvproj");
    let text = std::str::from_utf8(bytes).expect("fixture is UTF-8");
    text.strip_prefix('\u{feff}').unwrap_or(text).to_owned()
}

#[test]
fn complete_mvproj_fixture_deserializes_and_round_trips() {
    let json = fixture();
    let project = Project::from_json(&json).expect("full .mvproj deserializes");
    assert_eq!(project.compositions.len(), 2);
    assert_eq!(project.compositions[0].role, CompositionRole::Main);
    assert_eq!(project.compositions[1].role, CompositionRole::PreComp);
    assert_eq!(
        project.compositions[0].layers[0].blend_mode,
        BlendMode::Normal
    );
    assert_eq!(project.compositions[1].layers[0].kind, LayerKind::Shape);
    assert_eq!(project.mood_palette.name, "Midnight Neon");
    assert_eq!(project.quick_metadata.title_layout, TitleLayout::BottomLeft);
    assert_eq!(project.audio_settings.eq_mode, EqApplicationMode::Track);
    assert_eq!(
        project.lyric_document.source_format,
        LyricFormat::EnhancedLrc
    );
    assert_eq!(project.lyric_document.lines[0].words.len(), 4);
    assert_eq!(
        project.lyric_document.animation.loop_animation,
        LyricAnimation::Glow
    );
    assert_eq!(project.transitions[0].transition, TransitionKind::Dissolve);
    assert_eq!(
        project.export_config.aspect_ratio,
        AspectRatio::Landscape16x9
    );
    assert_eq!(project.export_config.resolution, Resolution::FullHd1080p);
    assert_eq!(project.export_config.fps, 60);
    assert_eq!(project.export_config.codec, VideoCodec::H264);

    let serialized = project.to_json().expect("project serializes");
    let decoded = Project::from_json(&serialized).expect("serialized project deserializes");
    assert_eq!(decoded, project);
}

#[test]
fn command_stack_supports_transactional_undo_redo_and_branching() {
    let mut project = Project::default();
    let initial = project.clone();
    let mut history = CommandStack::new(2);

    history
        .execute("Rename project", &mut project, |project| {
            project.name = "First edit".into();
            Ok(())
        })
        .expect("first edit");
    history
        .execute("Enable EQ", &mut project, |project| {
            project.audio_settings = AudioSettings {
                eq_enabled: true,
                ..AudioSettings::default()
            };
            Ok(())
        })
        .expect("second edit");
    assert_eq!(history.state().undo_count, 2);
    assert_eq!(history.undo_label(), Some("Enable EQ"));

    assert_eq!(
        history.undo(&mut project).expect("undo"),
        Some("Enable EQ".into())
    );
    assert!(!project.audio_settings.eq_enabled);
    assert_eq!(history.redo_label(), Some("Enable EQ"));
    assert_eq!(
        history.redo(&mut project).expect("redo"),
        Some("Enable EQ".into())
    );
    assert!(project.audio_settings.eq_enabled);
    assert_eq!(
        history.undo(&mut project).expect("undo again"),
        Some("Enable EQ".into())
    );
    history
        .execute("Branch edit", &mut project, |project| {
            project.name = "Branch".into();
            Ok(())
        })
        .expect("new branch edit");
    assert!(!history.can_redo());

    history.undo(&mut project).expect("undo branch edit");
    history.undo(&mut project).expect("undo first edit");
    assert_eq!(project, initial);
    assert!(history.undo(&mut project).expect("empty undo").is_none());
}

#[test]
fn command_stack_rolls_back_failed_mutations_and_detects_external_edits() {
    let mut project = Project::default();
    let original = project.clone();
    let mut history = CommandStack::default();

    let error = history
        .execute("Fail", &mut project, |project| {
            project.name = "Partially mutated".into();
            Err(project_schema::AppError::validation("invalid edit"))
        })
        .expect_err("failed edit should be returned");
    assert_eq!(error.code, "validation");
    assert_eq!(project, original);
    assert!(!history.can_undo());

    history
        .execute("Rename", &mut project, |project| {
            project.name = "Recorded".into();
            Ok(())
        })
        .expect("valid edit");
    project.name = "External".into();
    let error = history
        .undo(&mut project)
        .expect_err("external changes are not silently overwritten");
    assert_eq!(error.code, "history_conflict");
    assert_eq!(project.name, "External");
    assert!(history.can_undo());
}

#[test]
fn command_stack_rejects_invalid_and_no_op_edits_and_enforces_capacity() {
    let mut project = Project::default();
    let initial = project.clone();
    let mut history = CommandStack::new(1);

    let error = history
        .execute("Invalid opacity", &mut project, |project| {
            project.compositions[0].layers.push(project_schema::Layer {
                opacity: 1.5,
                ..project_schema::Layer::default()
            });
            Ok(())
        })
        .expect_err("invalid state must not be recorded");
    assert_eq!(error.code, "validation");
    assert_eq!(project, initial);
    assert!(!history.can_undo());

    history
        .execute("No change", &mut project, |_| Ok(()))
        .expect("no-op succeeds");
    assert!(!history.can_undo());

    history
        .execute("First", &mut project, |project| {
            project.name = "First".into();
            Ok(())
        })
        .expect("first");
    history
        .execute("Second", &mut project, |project| {
            project.name = "Second".into();
            Ok(())
        })
        .expect("second");
    assert_eq!(history.state().undo_count, 1);
    assert_eq!(
        history.undo(&mut project).expect("undo retained command"),
        Some("Second".into())
    );
    assert_eq!(project.name, "First");
    assert!(history
        .undo(&mut project)
        .expect("evicted command")
        .is_none());
}

#[test]
fn validation_rejects_bad_project_invariants() {
    let mut project = Project::default();
    project.compositions[0].frame_rate = f32::NAN;
    assert_eq!(
        project
            .validate()
            .expect_err("NaN frame rate rejected")
            .code,
        "validation"
    );

    let mut project = Project::default();
    project.compositions[0].layers.push(project_schema::Layer {
        start_ms: 10,
        end_ms: 2,
        ..project_schema::Layer::default()
    });
    assert_eq!(
        project
            .validate()
            .expect_err("reversed layer timing rejected")
            .code,
        "validation"
    );
}

#[test]
fn export_config_defaults_to_1080p_60fps_h264() {
    let config = ExportConfig::default();
    assert_eq!(config.aspect_ratio, AspectRatio::Landscape16x9);
    assert_eq!(config.resolution, Resolution::FullHd1080p);
    assert_eq!(config.fps, 60);
    assert_eq!(config.codec, VideoCodec::H264);
}

#[test]
fn independent_scene_images_round_trip_and_participate_in_undo(
) -> Result<(), Box<dyn std::error::Error>> {
    use project_schema::{CenterImage, CenterImageShape};
    let mut project = Project::from_json(&fixture())?;
    assert!(!project.quick_metadata.background_cover);
    assert!(project.quick_metadata.center_image.is_none());

    let mut history = CommandStack::default();
    history.execute("Background and center", &mut project, |p| {
        p.quick_metadata.background_media = Some("images/landscape.webp".into());
        p.quick_metadata.background_cover = true;
        p.quick_metadata.center_image = Some(CenterImage {
            source: "builtin-scene://aurora-lake.webp".into(),
            shape: CenterImageShape::RoundedSquare,
            size_percent: 58,
        });
        Ok(())
    })?;
    let initial = project.clone();
    let mut legacy = serde_json::to_value(&initial)?;
    legacy["quickMetadata"]["centerImage"]
        .as_object_mut()
        .unwrap()
        .remove("sizePercent");
    assert_eq!(Project::from_json(&legacy.to_string())?, initial);
    for size in [9, 101] {
        legacy["quickMetadata"]["centerImage"]["sizePercent"] = size.into();
        assert!(Project::from_json(&legacy.to_string()).is_err());
    }
    for size in [10, 100] {
        history.execute("Resize center photo", &mut project, |p| {
            p.quick_metadata.center_image.as_mut().unwrap().size_percent = size;
            Ok(())
        })?;
        assert_eq!(Project::from_json(&project.to_json()?)?, project);
    }
    history.undo(&mut project)?;
    assert_eq!(
        project
            .quick_metadata
            .center_image
            .as_ref()
            .unwrap()
            .size_percent,
        10
    );
    history.redo(&mut project)?;
    assert_eq!(
        project
            .quick_metadata
            .center_image
            .as_ref()
            .unwrap()
            .size_percent,
        100
    );
    for shape in [
        CenterImageShape::Square,
        CenterImageShape::RoundedSquare,
        CenterImageShape::Circle,
    ] {
        history.execute("Mask", &mut project, |p| {
            p.quick_metadata.center_image.as_mut().unwrap().shape = shape;
            Ok(())
        })?;
        assert_eq!(Project::from_json(&project.to_json()?)?, project);
    }
    history.execute("Clear outer photo", &mut project, |p| {
        p.quick_metadata.background_media = None;
        p.quick_metadata.background_cover = false;
        Ok(())
    })?;
    assert_eq!(
        project.quick_metadata.center_image.as_ref().unwrap().shape,
        CenterImageShape::Circle
    );
    history.undo(&mut project)?;
    assert_eq!(
        project.quick_metadata.background_media,
        initial.quick_metadata.background_media
    );
    assert!(project.quick_metadata.background_cover);
    history.redo(&mut project)?;
    assert!(project.quick_metadata.background_media.is_none());
    assert!(project.quick_metadata.center_image.is_some());
    Ok(())
}

#[test]
fn title_cards_round_trip_without_changing_legacy_or_timed_text() {
    let mut old = Project::from_json(&fixture()).unwrap();
    assert!(old.quick_metadata.title_card.is_none());
    let lyrics = old.lyric_document.clone();
    let style = serde_json::json!({
        "x": 50.0, "y": 45.0, "width": 21.0, "height": 10.0, "align": "center",
        "fontFamily": "Segoe UI", "fontSizePx": 65, "color": "#f4FeFF", "weight": 700,
    });
    let card = serde_json::json!({
        "enabled": true, "templateId": "lotus", "title": style, "artist": style,
        "quotes": [{ "text": "Trời xanh\nGió ngừng", "style": style }]
    });
    old.quick_metadata.title_card = Some(serde_json::from_value(card).unwrap());
    let mut project = Project::from_json(&old.to_json().unwrap()).unwrap();
    assert_eq!(project, old);
    assert_eq!(project.lyric_document, lyrics);
    let card = project.quick_metadata.title_card.as_mut().unwrap();
    card.quotes[0].style.x = f32::NAN;
    assert!(project.validate().is_err());
    let mut invalid = serde_json::to_value(&old).unwrap();
    let slot = &mut invalid["quickMetadata"]["titleCard"];
    slot["quotes"] = serde_json::json!(vec![slot["quotes"][0].clone(); 7]);
    assert!(Project::from_json(&invalid.to_string()).is_err());
    old.quick_metadata.title_card.as_mut().unwrap().artist.color = "#Hello!".into();
    assert!(old.to_json().is_err());
}

#[test]
fn dj_settings_are_optional_and_roundtrip_without_mutating_other_audio() {
    use project_schema::{DjControls, DjSettings, DjStyle};
    let mut legacy = Project::from_json(&fixture()).unwrap();
    assert!(legacy.audio_settings.dj.is_none());
    let old = legacy.audio_settings.clone();
    let selected = DjSettings {
        enabled: true,
        style: DjStyle::Nonstop,
        intensity: 68,
        controls: None,
    };
    legacy.audio_settings.dj = Some(selected);
    let text = legacy.to_json().unwrap();
    assert!(text.contains("\"nonstop\""));
    let mut reloaded = Project::from_json(&text).unwrap();
    assert_eq!(reloaded.audio_settings.active_dj(), Some(selected));
    reloaded.audio_settings.dj.as_mut().unwrap().enabled = false;
    assert!(reloaded.audio_settings.active_dj().is_none());
    assert_eq!(
        reloaded.audio_settings.dj.as_mut().unwrap().style,
        DjStyle::Nonstop
    );
    reloaded.audio_settings.dj.as_mut().unwrap().intensity = 101;
    assert!(reloaded.validate().is_err());
    reloaded.audio_settings.dj = Some(DjSettings {
        controls: Some(DjControls {
            bass: 135,
            drive: 70,
            pump: 150,
            echo: 0,
            level_match: true,
        }),
        ..selected
    });
    let round_trip = Project::from_json(&reloaded.to_json().unwrap()).unwrap();
    assert_eq!(round_trip.audio_settings.dj, reloaded.audio_settings.dj);
    let controls = reloaded
        .audio_settings
        .dj
        .as_mut()
        .unwrap()
        .controls
        .as_mut()
        .unwrap();
    controls.pump = 201;
    assert!(reloaded.validate().is_err());
    reloaded.audio_settings.dj = None;
    assert_eq!(reloaded.audio_settings, old);
}
