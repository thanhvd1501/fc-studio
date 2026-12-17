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
    description: Option<String>,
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
fn atmosphere_names_and_scene_indices_stay_compatible() -> Result<(), Box<dyn Error>> {
    let masters: Vec<Master> =
        serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
    let mut project = Project::default();
    let mut scene = masters[0].scene.clone();
    let names = [
        "horizon", "aurora", "smoke", "gold", "prism", "dream",
        "silkCurtain", "sunShafts", "lunarHalo", "lensBokeh", "nebula",
        "waterCaustics", "velvetDunes", "anamorphicFlare",
    ];
    for (index, name) in names.into_iter().enumerate() {
        let atmosphere: Atmosphere = serde_json::from_value(name.into())?;
        assert_eq!(atmosphere as usize, index, "GPU mode mismatch: {name}");
        scene.atmosphere = Some(atmosphere);
        project.scene_fx = Some(scene.clone());
        assert_eq!(Project::from_json(&project.to_json()?)?, project);
    }
    Ok(())
}

#[test]
fn every_catalog_entry_round_trips_in_a_project() -> Result<(), Box<dyn Error>> {
    let moods: Vec<MoodPalette> =
        serde_json::from_str(include_str!("../../../assets/presets/moods.json"))?;
    let masters: Vec<Master> =
        serde_json::from_str(include_str!("../../../assets/presets/masters.json"))?;
    let transitions: Vec<Transition> =
        serde_json::from_str(include_str!("../../../assets/presets/transitions.json"))?;
    assert_eq!(moods.len(), 19);
    let mut names = HashSet::new();
    let mut swatches = HashSet::new();
    for mood in &moods {
        assert!(!mood.name.trim().is_empty() && names.insert(mood.name.as_str()));
        assert!(swatches.insert((&mood.primary, &mood.secondary, &mood.accent)));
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
        ("orbit-relay", Visualizer::OrbitRelay),
        ("iris-weave", Visualizer::IrisWeave),
        ("capsule-rail", Visualizer::CapsuleRail),
        ("mirror-steps", Visualizer::MirrorSteps),
        ("satin-delta", Visualizer::SatinDelta),
        ("phase-scope", Visualizer::PhaseScope),
        ("nova-dust", Visualizer::NovaDust),
        ("photon-mesh", Visualizer::PhotonMesh),
        ("studio-five", Visualizer::StudioFive),
        ("quiet-wings", Visualizer::QuietWings),
    ]);
    let mut confirmed = 0;
    let originals = HashSet::from(["Golden Hour", "Glacier", "Velvet Dusk", "Midnight Neon"]);
    assert!(originals.is_subset(&names));
    assert!(masters.len() >= 6 + new_masters.len());
    for m in masters {
        assert!(!m.name.is_empty() && ids.insert(m.scene.preset.clone()));
        if (m.scene.visualizer as u32) >= Visualizer::OrbitRelay as u32 {
            assert!(m.description.as_ref().is_some_and(|s| !s.trim().is_empty()));
        }
        assert_eq!(m.moods.len(), names.len(), "{}", m.name);
        assert_eq!(
            m.moods.iter().map(String::as_str).collect::<HashSet<_>>(),
            names,
            "{}",
            m.name
        );
        assert!(originals.contains(m.moods[0].as_str()));
        if let Some(visualizer) = new_masters.get(m.scene.preset.as_str()) {
            assert_eq!(m.scene.visualizer, *visualizer);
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
