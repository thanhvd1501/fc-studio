mod support;

use media_decoder::video::{ExportDecoder, FrameRate, PreviewDecoder, VideoSource};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn temp_file(suffix: &str) -> PathBuf {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "fc-media-decoder-{}-{nonce}-{sequence}.{suffix}",
        std::process::id()
    ))
}

fn fixture(ffmpeg: &Path) -> Option<PathBuf> {
    let path = temp_file("mkv");
    let raw_path = temp_file("yuv");
    let mut bytes = Vec::new();
    for index in 0..30 {
        bytes.extend(std::iter::repeat_n(16 + index * 6, 64 * 48));
        bytes.extend(std::iter::repeat_n(128, 64 * 48 / 2));
    }
    fs::write(&raw_path, bytes).expect("write indexed lossless fixture");
    let result = Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "yuv420p",
            "-video_size",
            "64x48",
            "-framerate",
            "30",
            "-i",
        ])
        .arg(&raw_path)
        .args([
            "-an",
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "yuv420p",
            "-color_range",
            "tv",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-y",
        ])
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = fs::remove_file(raw_path);
    if result.is_ok_and(|status| status.success()) {
        Some(path)
    } else {
        let _ = fs::remove_file(path);
        None
    }
}

#[test]
fn export_emits_exact_cfr_frame_count_and_nv12_planes() {
    let Some(sidecar) = support::test_sidecar() else {
        eprintln!("skipped: ffmpeg.exe and ffprobe.exe are not bundled; set FC_STUDIO_FFMPEG to run the integration test");
        return;
    };
    let source_path = fixture(sidecar.ffmpeg_path())
        .expect("test FFmpeg must support rawvideo and lossless FFV1");
    let source = VideoSource::file(&source_path).expect("generated test video exists");
    let rate = FrameRate::new(30, 1).expect("positive test fps");
    let mut decoder =
        ExportDecoder::open(sidecar, source, rate, 1_000).expect("probe and start FFmpeg decoder");
    assert_eq!(decoder.frame_count(), 30);
    let mut count = 0;
    while let Some(frame) = decoder.next_frame().expect("decode a complete NV12 frame") {
        assert_eq!(frame.frame_index, count);
        assert_eq!((frame.width, frame.height), (64, 48));
        assert_eq!(frame.y.len(), 64 * 48);
        assert_eq!(frame.uv.len(), 64 * 48 / 2);
        assert!(
            frame
                .y
                .iter()
                .all(|value| value.abs_diff(16 + count as u8 * 6) <= 1),
            "frame {count} must carry its known luma value; got {}",
            frame.y[0]
        );
        count += 1;
    }
    assert_eq!(count, 30);
    for index in [17, 2, 29, 0] {
        let frame = decoder
            .frame(index)
            .expect("seek exact indexed lossless frame");
        assert!(frame.y[0].abs_diff(16 + index as u8 * 6) <= 1);
    }
    drop(decoder);
    let _ = fs::remove_file(source_path);
}

fn wait_until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "preview did not produce the requested frame within five seconds"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn preview_prefetches_four_frames_and_loops_without_a_gap() {
    let Some(sidecar) = support::test_sidecar() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let path = fixture(sidecar.ffmpeg_path()).expect("create indexed lossless video");
    let preview = PreviewDecoder::open(sidecar, VideoSource::file(&path).unwrap(), true)
        .expect("open preview");
    preview.request_frame(0).unwrap();
    wait_until(|| preview.newest_frame_shared().unwrap().is_some());
    let retained = preview.newest_frame_shared().unwrap().unwrap();
    for index in 0..60u64 {
        assert_eq!(preview.request_frame(index).unwrap(), index);
        wait_until(|| {
            preview.frames().is_ok_and(|frames| {
                frames.len() == 4
                    && frames
                        .last()
                        .is_some_and(|frame| frame.frame_index == index + 3)
            })
        });
        let frame = preview
            .newest_frame()
            .unwrap()
            .expect("requested frame remains in ring");
        assert_eq!(frame.frame_index, index);
        assert!(frame.y[0].abs_diff(16 + (index % 30) as u8 * 6) <= 1);
        assert!(preview.last_error().unwrap().is_none());
    }
    assert_eq!(retained.frame_index, 0);
    assert!(retained.y.iter().all(|value| value.abs_diff(16) <= 1));
    assert!(preview.process_starts() <= 2, "normal playback and EOF looping must retain the process, with at most one hardware fallback");
    preview.request_frame(200).unwrap();
    preview.request_frame(2).unwrap();
    wait_until(|| {
        preview
            .newest_frame()
            .is_ok_and(|frame| frame.is_some_and(|frame| frame.frame_index == 2))
    });
    drop(preview);
    let _ = fs::remove_file(path);
}

#[test]
fn repeated_and_advancing_live_requests_do_not_starve_decoder_startup() {
    let Some(sidecar) = support::test_sidecar() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let path = fixture(sidecar.ffmpeg_path()).expect("create indexed lossless video");
    let preview = PreviewDecoder::open(sidecar, VideoSource::file(&path).unwrap(), true).unwrap();
    wait_until(|| {
        preview.request_frame(0).unwrap();
        assert!(preview.last_error().unwrap().is_none());
        preview.newest_frame().unwrap().is_some()
    });
    let mut observed = 0;
    for frame in 0..60 {
        preview.request(frame * 1_000 / 60).unwrap();
        if preview.newest_frame().unwrap().is_some() {
            observed += 1;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(
        observed > 20,
        "live 60Hz playhead should observe decoded frames during playback"
    );
    assert!(
        preview.process_starts() <= 2,
        "forward live requests must reuse the initial process"
    );
    drop(preview);
    let _ = fs::remove_file(path);
}

#[test]
fn looped_export_and_fractional_fps_have_exact_output_counts() {
    let Some(sidecar) = support::test_sidecar() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let path = fixture(sidecar.ffmpeg_path()).expect("create lossless video");
    let mut looped = ExportDecoder::open_looped(
        sidecar.clone(),
        VideoSource::file(&path).unwrap(),
        FrameRate::new(30, 1).unwrap(),
        2_000,
    )
    .unwrap();
    for index in 0..60 {
        let frame = looped.next_frame().unwrap().expect("looped export frame");
        assert_eq!(frame.frame_index, index);
        assert!(frame.y[0].abs_diff(16 + (index % 30) as u8 * 6) <= 1);
    }
    assert!(looped.next_frame().unwrap().is_none());
    drop(looped);
    let mut fractional = ExportDecoder::open_looped(
        sidecar,
        VideoSource::file(&path).unwrap(),
        FrameRate::new(30_000, 1_001).unwrap(),
        1_001,
    )
    .unwrap();
    assert_eq!(fractional.frame_count(), 30);
    let mut count = 0;
    while fractional.next_frame().unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, 30);
    drop(fractional);
    let _ = fs::remove_file(path);
}

#[test]
fn uneven_vfr_loop_uses_same_absolute_timeline_in_preview_and_export() {
    let Some(sidecar) = support::test_sidecar() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let original = fixture(sidecar.ffmpeg_path()).expect("create lossless indexed fixture");
    let vfr = temp_file("mkv");
    let output = Command::new(sidecar.ffmpeg_path())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&original)
        .args([
            "-vf",
            "select=eq(n\\,0)+eq(n\\,3)+eq(n\\,9)+eq(n\\,15)+eq(n\\,21)+eq(n\\,27)",
            "-fps_mode",
            "vfr",
            "-c:v",
            "ffv1",
            "-color_range",
            "tv",
            "-colorspace",
            "bt709",
            "-y",
        ])
        .arg(&vfr)
        .stdin(Stdio::null())
        .output()
        .expect("make variable-presentation-time fixture");
    assert!(
        output.status.success(),
        "VFR fixture: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let preview =
        PreviewDecoder::open(sidecar.clone(), VideoSource::file(&vfr).unwrap(), true).unwrap();
    let rate = preview.info().source_frame_rate;
    let mut export =
        ExportDecoder::open_looped(sidecar, VideoSource::file(&vfr).unwrap(), rate, 3_000).unwrap();
    let mut expected = Vec::new();
    while let Some(frame) = export.next_frame().unwrap() {
        expected.push(frame);
    }
    drop(export);
    assert!(
        expected.len() > 30,
        "fixture must cross multiple loop boundaries"
    );
    for (index, expected_frame) in expected.iter().enumerate() {
        let index = index as u64;
        assert_eq!(preview.request_frame(index).unwrap(), index);
        wait_until(|| preview.newest_frame().unwrap().is_some());
        let actual = preview.newest_frame().unwrap().unwrap();
        assert_eq!(actual.frame_index, index);
        assert_eq!(
            actual.y, expected_frame.y,
            "VFR loop sample at absolute frame {index}"
        );
        assert_eq!(actual.uv, expected_frame.uv);
    }
    assert!(preview.process_starts() <= 2);
    // A backward scrub must reproduce the same absolute presentation sample.
    preview.request_frame(2).unwrap();
    wait_until(|| preview.newest_frame().unwrap().is_some());
    assert_eq!(preview.newest_frame().unwrap().unwrap().y, expected[2].y);
    drop(preview);
    let _ = fs::remove_file(original);
    let _ = fs::remove_file(vfr);
}

#[test]
fn packaged_loop_skips_elapsed_cycles_but_keeps_absolute_frame_indices() {
    assert!(VideoSource::scene("builtin-loop://../aurora-drift.mp4").is_err());
    assert!(VideoSource::scene("builtin-loop://unlisted.mp4").is_err());
    let source = VideoSource::scene("builtin-loop://aurora-drift.mp4").unwrap();
    let Some(sidecar) = support::test_sidecar() else {
        eprintln!("skipped: install FFmpeg sidecars or set FC_STUDIO_FFMPEG");
        return;
    };
    let info = sidecar.probe(&source).unwrap();
    assert_eq!(info.loop_period, Some(144));
    assert_eq!(info.source_frame_rate.loop_sample(5_999.999), 143);
    assert_eq!(info.source_frame_rate.loop_sample(6_000.000), 144);
    let poster = sidecar.poster_jpeg(&source).unwrap();
    assert!(poster.starts_with(&[0xff, 0xd8]));
    let preview = PreviewDecoder::open(sidecar, source, true).unwrap();
    let seek = |index| {
        preview.request_frame(index).unwrap();
        wait_until(|| {
            preview
                .newest_frame_shared()
                .unwrap()
                .is_some_and(|frame| frame.frame_index == index)
        });
        preview.newest_frame_shared().unwrap().unwrap()
    };
    let first = seek(0);
    let next = seek(1);
    let far = seek(144 * 200 + 1);
    assert_eq!(next.y, far.y);
    assert_eq!(next.uv, far.uv);
    let last = seek(143);
    let starts = preview.process_starts();
    assert_ne!(last.y, first.y);
    assert_eq!(seek(144).y, first.y);
    assert_eq!(seek(145).y, next.y);
    assert_eq!(preview.process_starts(), starts);
}

#[test]
fn installed_loop_gallery_has_unique_resolvable_clips_and_posters() {
    let gallery: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../../assets/loops/gallery.json")).unwrap();
    let sidecar = support::test_sidecar();
    let mut ids = std::collections::HashSet::new();
    assert!(gallery.len() >= 10);
    for clip in &gallery {
        let id = clip["id"].as_str().unwrap();
        assert!(ids.insert(id));
        assert!(clip["name"].as_str().is_some_and(|s| !s.trim().is_empty()));
        assert!(clip["mood"].as_str().is_some_and(|s| !s.trim().is_empty()));
        let source = VideoSource::scene(&format!("builtin-loop://{id}.mp4")).unwrap();
        let VideoSource::File(ref path) = source else {
            panic!("expected a bundled clip")
        };
        let webp = fs::read(path.with_extension("webp")).unwrap();
        assert!(webp.starts_with(b"RIFF") && webp.get(8..12) == Some(&b"WEBP"[..]));
        if let Some(sidecar) = &sidecar {
            let info = sidecar.probe(&source).unwrap();
            assert_eq!((info.width, info.height), (1280, 720));
            assert_eq!(info.source_frame_rate, FrameRate::new(24, 1).unwrap());
            assert!(
                info.loop_period.is_some(),
                "{id}: expected a stable frame count"
            );
        }
    }
}
