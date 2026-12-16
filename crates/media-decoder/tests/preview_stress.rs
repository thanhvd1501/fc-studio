//! Explicit target-machine stress smoke test. It records frame availability,
//! checks ring bounds under a moving 60 Hz playhead and checks prompt shutdown.
//! CPU-utilization acceptance still requires external process telemetry.

mod support;

use media_decoder::video::{FfmpegSidecar, PreviewDecoder, VideoSource};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn fixture(sidecar: &FfmpegSidecar) -> Fixture {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "fc-preview-stress-{}-{nonce}.mp4",
        std::process::id()
    ));
    let fixture = Fixture(path);
    let status = Command::new(sidecar.ffmpeg_path())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=60",
            "-t",
            "1",
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "28",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-y",
        ])
        .arg(&fixture.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
        .expect("run FFmpeg fixture encoder");
    assert!(status.success(), "FFmpeg fixture encode must succeed");
    fixture
}

#[test]
#[ignore = "requires FFmpeg sidecars and target hardware for two 1080p60 preview streams"]
fn two_1080p60_previews_accept_moving_playhead_without_starvation() {
    let duration_seconds = std::env::var("FC_STUDIO_STRESS_SECONDS")
        .ok()
        .map(|value| {
            value
                .parse::<u64>()
                .expect("FC_STUDIO_STRESS_SECONDS must be an integer")
        })
        .unwrap_or(5);
    assert!(
        (1..=3_600).contains(&duration_seconds),
        "stress duration must be between 1 and 3600 seconds"
    );
    let sidecar = support::test_sidecar().expect("install both FFmpeg sidecars");
    let fixture = fixture(&sidecar);
    // Stream-copy the short fixture to obtain a finite overlay covering the run.
    let overlay = Fixture(fixture.0.with_extension("overlay.mp4"));
    let status = Command::new(sidecar.ffmpeg_path())
        .args(["-v", "error", "-nostdin", "-stream_loop", "-1", "-i"])
        .arg(&fixture.0)
        .args([
            "-t",
            &(duration_seconds + 1).to_string(),
            "-c",
            "copy",
            "-y",
        ])
        .arg(&overlay.0)
        .status()
        .expect("create finite overlay");
    assert!(status.success(), "FFmpeg must write the finite overlay");
    let first = PreviewDecoder::open(
        sidecar.clone(),
        VideoSource::file(&fixture.0).unwrap(),
        true,
    )
    .expect("looping background");
    let second = PreviewDecoder::open(sidecar, VideoSource::file(&overlay.0).unwrap(), false)
        .expect("finite overlay");
    assert_eq!((first.info().width, first.info().height), (1920, 1080));
    assert_eq!(first.info().source_frame_rate.numerator, 60);
    let decoders = [&first, &second];
    let mut hits = [0usize; 2];
    let mut nonempty_ring_samples = [0usize; 2];
    eprintln!(
        "FC_STUDIO_STRESS_BEGIN pid={} seconds={duration_seconds}",
        std::process::id()
    );
    let begin = Instant::now();
    let mut ticks = 0u64;
    while begin.elapsed() < Duration::from_secs(duration_seconds) {
        let playhead_ms = ticks * 1_000 / 60;
        for decoder in decoders {
            decoder
                .request(playhead_ms)
                .expect("nonblocking playhead request");
        }
        for (index, decoder) in decoders.into_iter().enumerate() {
            if decoder
                .newest_frame_shared()
                .expect("inspect requested frame")
                .is_some()
            {
                hits[index] += 1;
            }
            // Snapshot copies are intentionally sampled less often than the
            // playhead updates, so this smoke test does not dominate the worker.
            if ticks.is_multiple_of(15) {
                let frames = decoder.frames().expect("inspect bounded ring");
                assert!(frames.len() <= 4, "preview ring must remain bounded");
                if !frames.is_empty() {
                    nonempty_ring_samples[index] += 1;
                }
            }
            assert!(decoder.last_error().expect("preview diagnostic").is_none());
        }
        ticks += 1;
        let deadline = begin + Duration::from_nanos(ticks * 1_000_000_000 / 60);
        if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            thread::sleep(remaining);
        }
    }
    for decoder in decoders {
        eprintln!(
            "final decoded index: {:?}",
            decoder.frames().unwrap().last().map(|f| f.frame_index)
        );
    }
    let starts = [first.process_starts(), second.process_starts()];
    eprintln!("FC_STUDIO_STRESS_END pid={}", std::process::id());
    eprintln!("two 1080p60 preview streams: {ticks} moving-playhead updates over {duration_seconds}s; matching-frame hits={hits:?}; nonempty-ring samples={nonempty_ring_samples:?}; process starts={starts:?}");
    for decoder in decoders {
        assert!(decoder.frames().expect("final ring").len() <= 4);
        assert!(decoder.last_error().expect("final diagnostic").is_none());
    }
    let shutdown = Instant::now();
    drop(first);
    drop(second);
    assert!(
        shutdown.elapsed() < Duration::from_secs(3),
        "dropping previews must kill and reap sidecars promptly"
    );
    assert!(
        hits.into_iter().all(|count| count > 0),
        "both streams must expose frames while the playhead keeps moving"
    );
    assert!(
        starts.into_iter().all(|count| count <= 2),
        "uninterrupted playback must reuse its decoder process (one hardware retry permitted)"
    );
}
