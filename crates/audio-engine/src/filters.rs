//! Real-time biquad filters.
//!
//! The filter state is `Copy` and all processing APIs work on caller-owned
//! slices.  In particular, `process_in_place` does not grow or allocate any
//! buffer, making it suitable for a cpal callback.

use project_schema::{BiquadBand, EqApplicationMode};

pub const MAX_BIQUAD_BANDS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiquadType {
    LowPass,
    HighPass,
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoefficients {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
}

impl BiquadCoefficients {
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    pub fn from_band(band: &BiquadBand, sample_rate: f32) -> Result<Self, String> {
        Self::design(
            BiquadType::Peak,
            band.frequency_hz,
            band.gain_db,
            band.q,
            sample_rate,
        )
    }

    pub fn design(
        kind: BiquadType,
        frequency_hz: f32,
        gain_db: f32,
        q: f32,
        sample_rate: f32,
    ) -> Result<Self, String> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err("sample rate must be finite and greater than zero".into());
        }
        if !frequency_hz.is_finite() || frequency_hz <= 0.0 || frequency_hz >= sample_rate * 0.5 {
            return Err("filter frequency must be inside (0, Nyquist)".into());
        }
        if !gain_db.is_finite() || !q.is_finite() || q <= 0.0 {
            return Err("filter gain and Q must be finite; Q must be greater than zero".into());
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = std::f32::consts::TAU * frequency_hz / sample_rate;
        let cos = w0.cos();
        let sin = w0.sin();
        let alpha = sin / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2) = match kind {
            BiquadType::Peak => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            BiquadType::LowPass => (
                (1.0 - cos) * 0.5,
                1.0 - cos,
                (1.0 - cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BiquadType::HighPass => (
                (1.0 + cos) * 0.5,
                -(1.0 + cos),
                (1.0 + cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BiquadType::LowShelf => {
                let beta = 2.0 * a.sqrt() * alpha.sqrt();
                (
                    (a + 1.0) - (a - 1.0) * cos + beta,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - beta,
                    (a + 1.0) + (a - 1.0) * cos + beta,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - beta,
                )
            }
            BiquadType::HighShelf => {
                let beta = 2.0 * a.sqrt() * alpha.sqrt();
                (
                    (a + 1.0) + (a - 1.0) * cos + beta,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - beta,
                    (a + 1.0) - (a - 1.0) * cos + beta,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - beta,
                )
            }
        };
        if !a0.is_finite() || a0.abs() < f32::EPSILON {
            return Err("invalid biquad coefficients".into());
        }
        Ok(Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadFilter {
    pub coefficients: BiquadCoefficients,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadFilter {
    pub const fn identity() -> Self {
        Self {
            coefficients: BiquadCoefficients::IDENTITY,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    pub fn new(coefficients: BiquadCoefficients) -> Self {
        Self {
            coefficients,
            ..Self::identity()
        }
    }

    pub fn peak(frequency_hz: f32, gain_db: f32, q: f32, sample_rate: f32) -> Result<Self, String> {
        Ok(Self::new(BiquadCoefficients::design(
            BiquadType::Peak,
            frequency_hz,
            gain_db,
            q,
            sample_rate,
        )?))
    }
    pub fn low_pass(frequency_hz: f32, q: f32, sample_rate: f32) -> Result<Self, String> {
        Ok(Self::new(BiquadCoefficients::design(
            BiquadType::LowPass,
            frequency_hz,
            0.0,
            q,
            sample_rate,
        )?))
    }
    pub fn high_pass(frequency_hz: f32, q: f32, sample_rate: f32) -> Result<Self, String> {
        Ok(Self::new(BiquadCoefficients::design(
            BiquadType::HighPass,
            frequency_hz,
            0.0,
            q,
            sample_rate,
        )?))
    }
    pub fn low_shelf(
        frequency_hz: f32,
        gain_db: f32,
        q: f32,
        sample_rate: f32,
    ) -> Result<Self, String> {
        Ok(Self::new(BiquadCoefficients::design(
            BiquadType::LowShelf,
            frequency_hz,
            gain_db,
            q,
            sample_rate,
        )?))
    }
    pub fn high_shelf(
        frequency_hz: f32,
        gain_db: f32,
        q: f32,
        sample_rate: f32,
    ) -> Result<Self, String> {
        Ok(Self::new(BiquadCoefficients::design(
            BiquadType::HighShelf,
            frequency_hz,
            gain_db,
            q,
            sample_rate,
        )?))
    }

    pub fn set_coefficients(&mut self, coefficients: BiquadCoefficients) {
        self.coefficients = coefficients;
    }
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
    #[inline]
    pub fn process_sample(&mut self, sample: f32) -> f32 {
        let value = if sample.is_finite() { sample } else { 0.0 };
        let output = self.coefficients.b0 * value
            + self.coefficients.b1 * self.x1
            + self.coefficients.b2 * self.x2
            - self.coefficients.a1 * self.y1
            - self.coefficients.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = value;
        self.y2 = self.y1;
        self.y1 = if output.is_finite() { output } else { 0.0 };
        self.y1
    }
    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        for sample in samples {
            *sample = self.process_sample(*sample);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqRoute {
    Output,
    Analysis,
}

impl EqRoute {
    pub fn from_application_mode(mode: EqApplicationMode) -> Self {
        match mode {
            EqApplicationMode::Track => Self::Analysis,
            EqApplicationMode::Global | EqApplicationMode::Master => Self::Output,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EqChain {
    filters: Vec<BiquadFilter>,
    pub enabled: bool,
    pub route: EqRoute,
}

impl EqChain {
    pub fn new() -> Self {
        Self {
            filters: Vec::new(),
            enabled: true,
            route: EqRoute::Output,
        }
    }
    pub fn with_bands(
        bands: &[BiquadBand],
        sample_rate: f32,
        enabled: bool,
        route: EqRoute,
    ) -> Result<Self, String> {
        if bands.len() > MAX_BIQUAD_BANDS {
            return Err(format!("at most {MAX_BIQUAD_BANDS} EQ bands are supported"));
        }
        let mut filters = Vec::with_capacity(bands.len());
        for band in bands.iter().filter(|band| band.enabled) {
            filters.push(BiquadFilter::new(BiquadCoefficients::from_band(
                band,
                sample_rate,
            )?));
        }
        Ok(Self {
            filters,
            enabled,
            route,
        })
    }
    pub fn from_settings(
        settings: &project_schema::AudioSettings,
        sample_rate: f32,
    ) -> Result<Self, String> {
        Self::with_bands(
            &settings.eq_bands,
            sample_rate,
            settings.eq_enabled,
            EqRoute::from_application_mode(settings.eq_mode),
        )
    }
    pub fn filters(&self) -> &[BiquadFilter] {
        &self.filters
    }
    pub fn filters_mut(&mut self) -> &mut [BiquadFilter] {
        &mut self.filters
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    pub fn set_route(&mut self, route: EqRoute) {
        self.route = route;
    }
    pub fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.reset();
        }
    }
    pub fn process_sample(&mut self, sample: f32) -> f32 {
        if !self.enabled {
            sample
        } else {
            self.filters
                .iter_mut()
                .fold(sample, |value, filter| filter.process_sample(value))
        }
    }
    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        if self.enabled {
            for sample in samples {
                *sample = self.process_sample(*sample);
            }
        }
    }
    /// Apply EQ to an output buffer and/or analysis buffer without allocating.
    /// The route controls which destination is changed; both slices may alias
    /// when only one signal is needed.
    pub fn process_routes(&mut self, output: &mut [f32], analysis: &mut [f32]) {
        if !self.enabled {
            return;
        }
        match self.route {
            EqRoute::Output => self.process_in_place(output),
            EqRoute::Analysis => self.process_in_place(analysis),
        }
    }
}

impl Default for EqChain {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulse_response_is_finite_and_stateful() {
        let mut filter = BiquadFilter::peak(1_000.0, 6.0, 1.0, 48_000.0).expect("coefficients");
        let first = filter.process_sample(1.0);
        let second = filter.process_sample(0.0);
        assert!(first.is_finite() && second.is_finite());
        assert_ne!(first, 0.0);
    }

    #[test]
    fn invalid_user_band_is_rejected() {
        let band = BiquadBand {
            frequency_hz: 0.0,
            gain_db: 4.0,
            q: 1.0,
            enabled: true,
        };
        assert!(EqChain::with_bands(&[band], 48_000.0, true, EqRoute::Output).is_err());
    }

    #[test]
    fn route_maps_track_to_analysis() {
        assert_eq!(
            EqRoute::from_application_mode(EqApplicationMode::Track),
            EqRoute::Analysis
        );
        assert_eq!(
            EqRoute::from_application_mode(EqApplicationMode::Master),
            EqRoute::Output
        );
    }
}
