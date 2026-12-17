use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Visualizer {
    RadialBars,
    SilkOscilloscope,
    DotMatrix3d,
    LiquidWave,
    VinylVu,
    EcgRing,
    EcgLine,
    RadialSpikes,
    DualMirrorWave,
    OrbitPulseRing,
    NeonCrown,
    PrismHud,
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
}

impl Visualizer {
    /// Whether this style uses the deterministic attack/release pulse.
    pub fn uses_pulse(self) -> bool {
        matches!(
            self,
            Self::RadialBars
                | Self::SilkOscilloscope
                | Self::DotMatrix3d
                | Self::LiquidWave
                | Self::VinylVu
                | Self::EcgRing
                | Self::EcgLine
                | Self::RadialSpikes
                | Self::DualMirrorWave
                | Self::OrbitPulseRing
                | Self::NeonCrown
                | Self::PrismHud
                | Self::FrostLotus
                | Self::SkylineFm
                | Self::DuneEcho
                | Self::EclipseTransit
                | Self::JadeCascade
                | Self::TidalHelix
                | Self::VoltageGate
                | Self::StereoDrift
                | Self::PolarCompass
                | Self::VioletVortex
                | Self::SynthwaveHighway
                | Self::CrystalForest
                | Self::NeonMonoliths
                | Self::VolcanicResonance
                | Self::CelestialIslands
                | Self::OrbitRelay
                | Self::IrisWeave
                | Self::CapsuleRail
                | Self::MirrorSteps
                | Self::SatinDelta
                | Self::PhaseScope
                | Self::NovaDust
                | Self::PhotonMesh
                | Self::StudioFive
                | Self::QuietWings
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Particles {
    Champagne,
    Embers,
    Stardust,
    Flares,
    NeonRain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Atmosphere {
    Horizon,
    Aurora,
    Smoke,
    Gold,
    Prism,
    Dream,
    // Append only: the scene shader takes the variant index + 1 (0 is off).
    SilkCurtain,
    SunShafts,
    LunarHalo,
    LensBokeh,
    Nebula,
    WaterCaustics,
    VelvetDunes,
    AnamorphicFlare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TransitionFamily {
    Split,
    Cube,
    Shutter,
    Zoom,
    Whirl,
    Slide,
    Fade,
    Iris,
    Wipe,
    Glitch,
    Ripple,
    Prism,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SceneFx {
    pub preset: String,
    pub visualizer: Visualizer,
    pub particles: Option<Particles>,
    pub atmosphere: Option<Atmosphere>,
    /// Independent of the atmosphere so a fan of beams can be layered over any scene.
    #[serde(default)]
    pub stage_lights: bool,
    pub wind: f32,
    pub position: [f32; 2],
    pub scale: f32,
    pub opacity: f32,
    pub bars: u32,
    pub kick: f32,
    pub pan: f32,
    pub zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TransitionStyle {
    pub family: TransitionFamily,
    pub angle: f32,
    pub frequency: f32,
}
