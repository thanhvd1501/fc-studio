use project_schema::*;
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    error::Error,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Master {
    name: String,
    background: Option<String>,
    moods: Vec<String>,
    scene: SceneFx,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transition {
    id: String,
    name: String,
    group: String,
    duration_ms: u32,
    intensity: f32,
    style: TransitionStyle,
}

#[test]
fn every_catalog_entry_round_trips_in_a_project() -> Result<(), Box<dyn Error>> {
    let moods: Vec<MoodPalette> =
        serde_json::from_str(include_str!("../../../assets/presets/moods.json"))?;
    let masters: Vec<Master> =
        serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
    let transitions: Vec<Transition> =
        serde_json::from_str(include_str!("../../../assets/presets/transitions.json"))?;
    let mut names = HashSet::new();
    for mood in &moods {
        assert!(names.insert(&mood.name));
        for color in [
            &mood.background,
            &mood.primary,
            &mood.secondary,
            &mood.accent,
            &mood.text,
            &mood.glow,
        ] {
            assert!(
                color.len() == 7
                    && color.starts_with('#')
                    && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
            );
        }
    }
    let mut project = Project::default();
    let mut ids = HashSet::new();
    let new_masters = HashMap::from([
        ("ecg-ring", Visualizer::EcgRing),
        ("ecg-line", Visualizer::EcgLine),
        ("radial-spikes", Visualizer::RadialSpikes),
        ("dual-mirror-wave", Visualizer::DualMirrorWave),
        ("orbit-pulse-ring", Visualizer::OrbitPulseRing),
        ("neon-crown", Visualizer::NeonCrown),
        ("prism-hud", Visualizer::PrismHud),
        ("frost-lotus", Visualizer::FrostLotus),
        ("skyline-fm", Visualizer::SkylineFm),
        ("dune-echo", Visualizer::DuneEcho),
        ("eclipse-transit", Visualizer::EclipseTransit),
        ("jade-cascade", Visualizer::JadeCascade),
        ("tidal-helix", Visualizer::TidalHelix),
        ("voltage-gate", Visualizer::VoltageGate),
        ("stereo-drift", Visualizer::StereoDrift),
        ("polar-compass", Visualizer::PolarCompass),
        ("violet-vortex", Visualizer::VioletVortex),
        ("synthwave-highway", Visualizer::SynthwaveHighway),
        ("crystal-forest", Visualizer::CrystalForest),
        ("neon-monoliths", Visualizer::NeonMonoliths),
        ("volcanic-resonance", Visualizer::VolcanicResonance),
        ("celestial-islands", Visualizer::CelestialIslands),
    ]);
    let mut confirmed = 0;
    let required_moods = HashSet::from(["Golden Hour", "Glacier", "Velvet Dusk", "Midnight Neon"]);
    assert!(masters.len() >= 6 + new_masters.len());
    for m in masters {
        assert!(!m.name.is_empty() && ids.insert(m.scene.preset.clone()));
        assert!(m.moods.iter().collect::<HashSet<_>>().len() >= 4);
        if let Some(visualizer) = new_masters.get(m.scene.preset.as_str()) {
            assert_eq!(m.scene.visualizer, *visualizer);
            assert_eq!(
                m.moods.iter().map(String::as_str).collect::<HashSet<_>>(),
                required_moods
            );
            assert!(m.scene.kick > 0.0);
            assert!(m.scene.visualizer.uses_pulse());
            assert!((128..=144).contains(&m.scene.bars));
            confirmed += 1;
        }
        assert_eq!(
            m.scene.stage_lights,
            matches!(
                m.scene.visualizer,
                Visualizer::NeonCrown
                    | Visualizer::PrismHud
                    | Visualizer::VoltageGate
                    | Visualizer::StereoDrift
                    | Visualizer::SynthwaveHighway
                    | Visualizer::CrystalForest
                    | Visualizer::VolcanicResonance
            ),
            "only the new stage presets opt into lights by default"
        );
        let matched = matches!(
            m.scene.visualizer,
            Visualizer::SynthwaveHighway | Visualizer::CrystalForest | Visualizer::NeonMonoliths
                | Visualizer::VolcanicResonance | Visualizer::CelestialIslands
        );
        assert_eq!(m.background.is_some(), matched);
        if let Some(ref uri) = m.background {
            let file = format!("ref-{}.webp", m.scene.preset);
            assert_eq!(uri, &format!("builtin-scene://{file}"));
            assert!(include_str!("../../../assets/backgrounds/gallery.txt").lines().any(|s| s == file));
        }
        project.quick_metadata.background_media = m.background;
        project.quick_metadata.background_cover = matched;
        project.quick_metadata.preset_background = matched;
        project.scene_fx = Some(m.scene);
        for name in m.moods {
            project.mood_palette = moods
                .iter()
                .find(|p| p.name == name)
                .ok_or("unknown mood")?
                .clone();
            assert_eq!(Project::from_json(&project.to_json()?)?, project);
        }
    }
    assert_eq!(confirmed, new_masters.len());
    ids.clear();
    let mut families = HashSet::new();
    let mut groups = HashSet::new();
    for preset in transitions {
        assert!(!preset.name.is_empty() && ids.insert(preset.id.clone()));
        families.insert(preset.style.family as u32);
        groups.insert(preset.group);
        project.transitions.push(TransitionClip {
            id: preset.id,
            from_layer_id: String::new(),
            to_layer_id: String::new(),
            start_ms: 0,
            end_ms: preset.duration_ms,
            duration_ms: preset.duration_ms,
            transition: TransitionKind::Custom,
            intensity: preset.intensity,
            style: Some(preset.style),
        });
    }
    assert!(ids.len() >= 110);
    assert_eq!(families.len(), 12);
    assert_eq!(groups.len(), 4);
    assert_eq!(Project::from_json(&project.to_json()?)?, project);
    Ok(())
}
