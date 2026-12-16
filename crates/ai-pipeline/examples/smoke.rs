//! Opt-in Windows GPU smoke test using generated input and verified model downloads.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let probe = ai_pipeline::provider_check();
    println!("DirectML {probe:?}");
    if std::env::args().any(|s| s == "--provider-only") {
        return probe.map_err(|e| e.message.into());
    }
    let dir = std::path::PathBuf::from(".tools/model-smoke");
    std::fs::create_dir_all(&dir)?;
    let input = dir.join("source.png");
    image::RgbImage::from_fn(518, 518, |x, y| {
        image::Rgb([(x / 2) as u8, (y / 2) as u8, 128])
    })
    .save(&input)?;
    let progress = |name: &str, n: u32, total: u32| println!("{name} {n}/{total}");
    let depth = ai_pipeline::depth(&dir, &input, &progress);
    println!("Depth {depth:?}");
    let pcm = (0..96000)
        .map(|i| ((i / 2) as f32 * 0.03).sin())
        .collect::<Vec<_>>();
    let stems = ai_pipeline::separate(&dir, &pcm, &progress);
    println!("Stems {stems:?}");
    if depth.is_err() || stems.is_err() {
        return Err("DirectML smoke failed".into());
    }
    Ok(())
}
