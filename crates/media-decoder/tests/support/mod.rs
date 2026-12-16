use media_decoder::video::FfmpegSidecar;

pub fn test_sidecar() -> Option<FfmpegSidecar> {
    // Cargo starts integration tests in the package directory.
    if std::env::var_os("FC_STUDIO_FFMPEG").is_none() {
        let directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tools/ffmpeg");
        for name in ["ffmpeg.exe", "ffmpeg"] {
            let path = directory.join(name);
            if path.is_file() {
                return Some(FfmpegSidecar::with_path(path).expect("matching development ffprobe"));
            }
        }
    }
    match FfmpegSidecar::discover() {
        Ok(sidecar) => Some(sidecar),
        Err(error) if error.code == "ffmpeg_not_found" => None,
        Err(error) => panic!("invalid FFmpeg sidecar configuration: {error}"),
    }
}
