#[cfg(windows)]
#[test]
#[ignore = "requires a Windows default render endpoint with WASAPI loopback"]
fn seek_while_playing_on_wasapi() {
    use crate::{CaptureEngine, CaptureSource, MasterClock, PlaybackEngine};
    use std::{
        sync::Arc,
        thread::sleep,
        time::{Duration, Instant},
    };

    let frames = 96_000;
    let pcm = (0..frames)
        .flat_map(|i| {
            let s = (i as f32 * std::f32::consts::TAU * 440.0 / 48000.0).sin() * 0.01;
            [s, s]
        })
        .collect();
    let clock = Arc::new(MasterClock::from_duration_frames(frames));
    let output = PlaybackEngine::try_new(Arc::new(pcm), clock).expect("default output");
    let mut loopback =
        CaptureEngine::try_new(CaptureSource::WasapiLoopback, 96000).expect("render loopback");
    output.play();
    for ms in [350, 20, 700, 100, 1100, 200] {
        output.seek_ms(ms);
        let start = Instant::now();
        while output.current_time_ms() <= ms {
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "clock stalled at {ms} ms"
            );
            sleep(Duration::from_millis(2));
        }
    }
    let start = Instant::now();
    let mut captured = [0.0; 4096];
    loop {
        let n = loopback.read_interleaved(&mut captured);
        if captured[..n].iter().any(|sample| sample.abs() > 0.00001) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "no loopback signal"
        );
        sleep(Duration::from_millis(5));
    }
    output.pause();
    assert!(!output.stream_error() && !loopback.stream_error());
}
