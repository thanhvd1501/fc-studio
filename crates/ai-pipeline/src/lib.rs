//! Offline DirectML inference. Only pinned, verified graphs enter the session.
use ort::{ep, session::Session, value::Tensor};
use project_schema::AppError;
use rustfft::{num_complex::Complex32, FftPlanner};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, AppError>;
fn err(e: impl std::fmt::Display) -> AppError {
    AppError::new("ai", e.to_string())
}
pub trait KaraokeSync {
    fn align(
        &self,
        vocal_envelope: &[f32],
        hop_seconds: f32,
        lyrics: &str,
    ) -> Result<project_schema::LyricDocument>;
}

struct Model(&'static str, &'static str, &'static str);
const DEPTH: Model = Model(
    "depth-v2-small",
    "onnx-community/depth-anything-v2-small/resolve/4472b7362082ad9968fee890ca0f1e5aca36b93d/onnx",
    "afb6a5c28f3b6bf1618c6e43f02073ef9dfdc70e937502d51603e57b0a1df10c",
);
const STEMS:[Model;3]=[
 Model("drums","MixDirective/open-unmix-umxhq-drums-onnx/resolve/47785d6b58acbda9a4db7f37f63703ac512e45aa","471628e1e48138a634f962a89f622929980cf5485ed0a4e6e648e9dfcd1145d9"),
 Model("bass","MixDirective/open-unmix-umxhq-bass-onnx/resolve/1e980d2915fe2c822925b2608d6d8e815d8d90e2","8931033f04666fdcf300d610579351d74275a6c55dd4346009290c844033726f"),
 Model("vocals","MixDirective/open-unmix-umxhq-vocals-onnx/resolve/e06097d3193a4c3168b5ddd2a479a680b1176c16","f27742bb52b24cb039614dc76d0764e279df3eb2a9d6daa82c6daee3369ec747")
];
type Progress<'a> = dyn Fn(&str, u32, u32) + 'a;

fn verify(path: &Path, hash: &str) -> Result<()> {
    let mut digest = Sha256::new();
    std::io::copy(&mut File::open(path).map_err(err)?, &mut digest).map_err(err)?;
    if format!("{:x}", digest.finalize()) != hash {
        return Err(err("SHA-256 mismatch"));
    }
    Ok(())
}
impl Model {
    fn session(&self, dir: &Path, progress: &Progress) -> Result<Session> {
        std::fs::create_dir_all(dir).map_err(err)?;
        let path = dir.join(format!("{}.onnx", self.0));
        if verify(&path, self.2).is_err() {
            let mut response = reqwest::blocking::Client::builder()
                .https_only(true)
                .timeout(std::time::Duration::from_secs(600))
                .build()
                .map_err(err)?
                .get(format!("https://huggingface.co/{}/model.onnx", self.1))
                .send()
                .and_then(|r| r.error_for_status())
                .map_err(err)?;
            let total = response.content_length().unwrap_or(0) as u32;
            let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
            let mut buffer = [0; 65536];
            let mut bytes = 0;
            loop {
                let n = response.read(&mut buffer).map_err(err)?;
                if n == 0 {
                    break;
                }
                bytes += n as u32;
                if bytes > 128 * 1024 * 1024 {
                    return Err(err("Model too large"));
                }
                tmp.write_all(&buffer[..n]).map_err(err)?;
                if bytes % 1048576 < n as u32 {
                    progress(self.0, bytes, total)
                }
            }
            verify(tmp.path(), self.2)?;
            tmp.persist(&path).map_err(err)?;
        }
        progress(self.0, 1, 1);
        directml(&path)
    }
}
fn directml(path: &Path) -> Result<Session> {
    let dll = std::env::current_exe()
        .map_err(err)?
        .with_file_name("onnxruntime.dll");
    ort::init_from(dll).map_err(err)?.commit();
    Session::builder()
        .map_err(err)?
        .with_parallel_execution(false)
        .map_err(err)?
        .with_memory_pattern(false)
        .map_err(err)?
        .with_execution_providers([ep::DirectML::default().build().error_on_failure()])
        .map_err(err)?
        .commit_from_file(path)
        .map_err(err)
}
/// Offline diagnostic with a fixed ONNX opset 17 graph: y = Relu(x), float[2].
pub fn provider_check() -> Result<()> {
    let graph: &[u8] = &[
        8, 8, 66, 2, 16, 17, 58, 51, 10, 12, 10, 1, 120, 18, 1, 121, 34, 4, 82, 101, 108, 117, 18,
        1, 103, 90, 15, 10, 1, 120, 18, 10, 10, 8, 8, 1, 18, 4, 10, 2, 8, 2, 98, 15, 10, 1, 121,
        18, 10, 10, 8, 8, 1, 18, 4, 10, 2, 8, 2,
    ];
    let tmp = tempfile::tempdir().map_err(err)?;
    let path = tmp.path().join("relu.onnx");
    std::fs::write(&path, graph).map_err(err)?;
    let mut session = directml(&path)?;
    let tensor = Tensor::from_array(([2usize], vec![-1f32, 2.])).map_err(err)?;
    let outputs = session.run(ort::inputs![tensor]).map_err(err)?;
    if outputs[0].try_extract_tensor::<f32>().map_err(err)?.1 != [0., 2.] {
        return Err(err("Unexpected ReLU result"));
    }
    Ok(())
}
fn output(dir: &Path, suffix: &str) -> Result<(tempfile::NamedTempFile, PathBuf)> {
    let tmp = tempfile::Builder::new()
        .suffix(suffix)
        .tempfile_in(dir)
        .map_err(err)?;
    let path = tmp.path().to_owned();
    Ok((tmp, path))
}
pub fn depth(dir: &Path, source: &Path, progress: &Progress) -> Result<PathBuf> {
    let image = image::ImageReader::open(source)
        .map_err(err)?
        .decode()
        .map_err(err)?;
    let mut model = DEPTH.session(dir, progress)?;
    const N: usize = 518;
    let resized = image
        .resize_exact(N as u32, N as u32, image::imageops::FilterType::CatmullRom)
        .to_rgb8();
    let mut data = vec![0.; 3 * N * N];
    for (i, p) in resized.pixels().enumerate() {
        for c in 0..3 {
            data[c * N * N + i] =
                (p[c] as f32 / 255. - [0.485, 0.456, 0.406][c]) / [0.229, 0.224, 0.225][c];
        }
    }
    let tensor = Tensor::from_array(([1, 3, N, N], data)).map_err(err)?;
    let result = model.run(ort::inputs![tensor]).map_err(err)?;
    let (shape, values) = result[0].try_extract_tensor::<f32>().map_err(err)?;
    if !shape.ends_with(&[518, 518])
        || values.len() != N * N
        || values.iter().any(|v| !v.is_finite())
    {
        return Err(err("Invalid depth output"));
    }
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    // GPU image cache uses sRGB textures. Encode linear depth for hardware decoding.
    let pixels: Vec<u8> = values
        .iter()
        .map(|&v| {
            let x = (v - min) / (max - min).max(1e-6);
            (255.
                * if x <= 0.0031308 {
                    12.92 * x
                } else {
                    1.055 * x.powf(1. / 2.4) - 0.055
                }) as u8
        })
        .collect();
    let (tmp, path) = output(dir, ".png")?;
    image::save_buffer(&path, &pixels, 518, 518, image::ColorType::L8).map_err(err)?;
    tmp.keep().map_err(err)?;
    Ok(path)
}

const N: usize = 4096;
const B: usize = N / 2 + 1;
const HOP: usize = 1024;
fn magnitude(pcm: &[f32], start: usize, count: usize) -> Vec<f32> {
    let fft = FftPlanner::new().plan_fft_forward(N);
    let mut buffer = vec![Complex32::default(); N];
    let mut data = vec![0.; 2 * B * count];
    let end = pcm.len() / 2 - 1;
    for ch in 0..2 {
        for t in 0..count {
            for (i, z) in buffer.iter_mut().enumerate() {
                let x = ((start + t) * HOP + i).abs_diff(N / 2) as f64 * 48000. / 44100.;
                let pos = x as usize;
                let sample = |j: usize| pcm[2 * (end - end.abs_diff(j % (2 * end))) + ch];
                let s = sample(pos) + (sample(pos + 1) - sample(pos)) * x.fract() as f32;
                *z = Complex32::new(
                    s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()),
                    0.,
                );
            }
            fft.process(&mut buffer);
            for k in 0..B {
                data[(ch * B + k) * count + t] = buffer[k].norm()
            }
        }
    }
    data
}
pub fn separate(dir: &Path, pcm: &[f32], progress: &Progress) -> Result<PathBuf> {
    if pcm.len() < 4 || pcm.len() % 2 != 0 {
        return Err(err("Load stereo audio first"));
    }
    let frames = 1 + pcm.len() / 2 * 44100 / 48000 / HOP;
    let mut levels = vec![[0f32; 3]; frames];
    for (s, m) in STEMS.iter().enumerate() {
        let mut session = m.session(dir, progress)?;
        for start in (0..frames).step_by(384) {
            let left = start.saturating_sub(64);
            let count = (start + 448).min(frames) - left;
            let data = magnitude(pcm, left, count);
            let input = Tensor::from_array(([1, 2, B, count], data)).map_err(err)?;
            let result = session.run(ort::inputs![input]).map_err(err)?;
            let (shape, values) = result[0].try_extract_tensor::<f32>().map_err(err)?;
            if **shape != [1, 2, B as i64, count as i64] {
                return Err(err("Invalid UMX output"));
            }
            for i in start..(start + 384).min(frames) {
                let energy = values[i - left..]
                    .iter()
                    .step_by(count)
                    .map(|x| x * x)
                    .sum::<f32>()
                    .sqrt();
                if !energy.is_finite() {
                    return Err(err("Non-finite stem"));
                }
                levels[i][s] = energy;
            }
            progress(m.0, (start + 384).min(frames) as u32, frames as u32);
        }
        let peak = levels.iter().map(|v| v[s]).fold(1e-6, f32::max);
        for row in &mut levels {
            row[s] /= peak
        }
    }
    let (mut tmp, path) = output(dir, ".umx")?;
    tmp.write_all(b"UMX1").map_err(err)?;
    for value in levels.into_iter().flatten() {
        tmp.write_all(&value.to_le_bytes()).map_err(err)?
    }
    tmp.keep().map_err(err)?;
    Ok(path)
}
#[test]
fn checksum_and_silence() {
    let Ok(tmp) = tempfile::NamedTempFile::new() else {
        panic!()
    };
    assert!(verify(tmp.path(), DEPTH.2).is_err());
    assert!(verify(
        tmp.path(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    )
    .is_ok());
    assert!(magnitude(&[0.; 100], 0, 2).iter().all(|&v| v == 0.));
}
