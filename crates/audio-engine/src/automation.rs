use crate::AudioFrameTable;
use project_schema::{AudioBinding, Signal};
use std::{cell::RefCell, io::Read};

#[derive(Default)]
struct Stems {
    path: String,
    frames: Vec<[f32; 3]>,
}
thread_local! {static CACHE:RefCell<Stems>=RefCell::default();}

fn load(path: &str) -> std::io::Result<Vec<[f32; 3]>> {
    let mut f = std::fs::File::open(path)?;
    let mut header = [0; 4];
    f.read_exact(&mut header)?;
    let n = f
        .metadata()?
        .len()
        .checked_sub(4)
        .ok_or(std::io::ErrorKind::InvalidData)?;
    if &header != b"UMX1" || n % 12 != 0 || n > 64 * 1024 * 1024 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; n as usize];
    f.read_exact(&mut bytes)?;
    Ok(bytes
        .chunks_exact(12)
        .map(|b| std::array::from_fn(|i| f32::from_le_bytes(std::array::from_fn(|j| b[4 * i + j]))))
        .collect())
}

/// Reconstruct a bounded exponential envelope from absolute time, including after a seek.
pub fn envelope(table: &AudioFrameTable, b: &AudioBinding, ms: f64, path: Option<&str>) -> f32 {
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let stem = match b.signal {
            Some(Signal::Drums) => Some(0),
            Some(Signal::Bass) => Some(1),
            Some(Signal::Vocals) => Some(2),
            _ => None,
        };
        if stem.is_some() {
            let Some(path) = path else { return 0. };
            if cache.path != path {
                cache.frames = load(path).unwrap_or_default();
                cache.path = path.into();
            }
        }
        let hz = if stem.is_some() {
            44100. / 1024.
        } else {
            table.fps as f64
        };
        let end = (ms * hz / 1000.) as usize;
        let window = (hz * 6. * b.attack.max(b.release) as f64 / 1000.).ceil() as usize;
        let alpha = |t: u16| {
            if t == 0 {
                1.
            } else {
                1. - (-1000. / (hz * t as f64)).exp() as f32
            }
        };
        let (attack, release) = (alpha(b.attack), alpha(b.release));
        let mut value = 0.;
        for i in end.saturating_sub(window)..=end {
            let x = match stem {
                Some(k) => cache.frames.get(i).map(|v| v[k]),
                None => table.frame(i).and_then(|a| a.band(b.band as usize)),
            }
            .filter(|v| v.is_finite())
            .unwrap_or_default()
            .clamp(0., 1.);
            value += (x - value) * if x > value { attack } else { release };
        }
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioBuffer, AudioFrameTable};
    #[test]
    fn seek_reconstructs_attack_and_release() -> Result<(), project_schema::AppError> {
        let mut table = AudioFrameTable::compute(&AudioBuffer::new(vec![0.; 96000])?)?;
        table.frames[0].bands[0] = 1.;
        let b = AudioBinding {
            signal: Some(Signal::Band),
            band: 0,
            amount: 1.,
            enabled: true,
            min: 0.,
            max: 1.,
            attack: 50,
            release: 150,
            parameter: "scale".into(),
            expression: None,
        };
        let first = envelope(&table, &b, 0., None);
        let tail = envelope(&table, &b, 100., None);
        assert!(first < 1. && tail > 0. && tail < first);
        assert_eq!(first, envelope(&table, &b, 0., None));
        Ok(())
    }
}
