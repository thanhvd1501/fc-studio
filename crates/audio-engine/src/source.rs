//! Audio source loading for local files and HTTP(S) URLs.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

use project_schema::AppError;

use crate::{decode_bytes, decode_file, AudioBuffer};

/// Upper bound for an HTTP download. Local files are decoded as streams by Symphonia.
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

/// A decoded track and optional same-name LRC sidecar.
#[derive(Debug, Clone)]
pub struct LoadedTrack {
    pub audio: AudioBuffer,
    pub lrc: Option<String>,
    pub source: String,
}

/// Decode a local track and load a same-name lrc sidecar when it exists.
pub fn load_file(path: impl AsRef<Path>) -> Result<LoadedTrack, AppError> {
    let path = path.as_ref();
    let audio = decode_file(path)?;
    let lrc = read_sidecar(path)?;
    Ok(LoadedTrack {
        audio,
        lrc,
        source: path.to_string_lossy().into_owned(),
    })
}

/// Download and decode a public HTTP(S) track. Suno share pages are resolved by
/// following an og:audio or audio_url embedded in the page before decoding.
pub fn load_url(url: &str) -> Result<LoadedTrack, AppError> {
    validate_url(url)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(45))
        .user_agent("fc-studio-audio-engine/0.1")
        .redirect(reqwest::redirect::Policy::limited(8))
        .build()
        .map_err(|error| AppError::new("audio_http", error.to_string()))?;
    let (resolved_url, bytes, content_type) = fetch_media(&client, url, 0)?;
    let extension = extension_hint(&resolved_url, content_type.as_deref());
    let audio = decode_bytes(bytes, extension.as_deref())?;
    Ok(LoadedTrack {
        audio,
        lrc: None,
        source: resolved_url,
    })
}

fn read_sidecar(path: &Path) -> Result<Option<String>, AppError> {
    let sidecar = sidecar_path(path);
    match fs::read_to_string(&sidecar) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AppError::new(
            "lrc_io",
            format!("{}: {}", sidecar.display(), error),
        )),
    }
}

fn sidecar_path(path: &Path) -> PathBuf {
    let mut sidecar = path.to_path_buf();
    sidecar.set_extension("lrc");
    sidecar
}

fn validate_url(url: &str) -> Result<(), AppError> {
    let parsed =
        reqwest::Url::parse(url).map_err(|error| AppError::new("audio_url", error.to_string()))?;
    match parsed.scheme() {
        "http" | "https" => Ok(()),
        scheme => Err(AppError::new(
            "audio_url",
            format!("Unsupported URL scheme: {scheme}"),
        )),
    }
}

fn fetch_media(
    client: &reqwest::blocking::Client,
    url: &str,
    depth: usize,
) -> Result<(String, Vec<u8>, Option<String>), AppError> {
    if depth > 2 {
        return Err(AppError::new("audio_url", "Too many media-page redirects"));
    }
    let mut response = client
        .get(url)
        .send()
        .map_err(|error| AppError::new("audio_http", error.to_string()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(AppError::new(
            "audio_http",
            format!("HTTP status {status} for {url}"),
        ));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if response
        .content_length()
        .is_some_and(|size| size > MAX_DOWNLOAD_BYTES)
    {
        return Err(AppError::new(
            "audio_http",
            format!("Download exceeds {} MiB", MAX_DOWNLOAD_BYTES / 1024 / 1024),
        ));
    }
    // Start small even if an untrusted server advertises a large content length.
    let mut bytes =
        Vec::with_capacity(response.content_length().unwrap_or(0).min(1024 * 1024) as usize);
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let read = response
            .read(&mut chunk)
            .map_err(|error| AppError::new("audio_http", error.to_string()))?;
        if read == 0 {
            break;
        }
        if bytes.len() as u64 + read as u64 > MAX_DOWNLOAD_BYTES {
            return Err(AppError::new(
                "audio_http",
                format!("Download exceeds {} MiB", MAX_DOWNLOAD_BYTES / 1024 / 1024),
            ));
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    if is_audio_content_type(content_type.as_deref()) || looks_like_audio(&bytes) {
        return Ok((response.url().as_str().to_owned(), bytes, content_type));
    }
    let html = String::from_utf8(bytes).map_err(|_| {
        AppError::new(
            "audio_http",
            "The URL returned neither audio nor UTF-8 media metadata",
        )
    })?;
    let candidate = extract_media_url(&html)
        .ok_or_else(|| AppError::new("audio_http", "No audio URL was found in the media page"))?;
    validate_url(&candidate)?;
    fetch_media(client, &candidate, depth + 1)
}

fn is_audio_content_type(content_type: Option<&str>) -> bool {
    content_type
        .map(|value| {
            let value = value.to_ascii_lowercase();
            value.starts_with("audio/") || value.contains("application/ogg")
        })
        .unwrap_or(false)
}

fn looks_like_audio(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF")
        || bytes.starts_with(b"OggS")
        || bytes.starts_with(b"fLaC")
        || bytes.starts_with(b"ID3")
        || (bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0)
}

fn extension_hint(url: &str, content_type: Option<&str>) -> Option<String> {
    if let Ok(parsed) = reqwest::Url::parse(url) {
        if let Some((_, extension)) = parsed.path().rsplit_once('.') {
            let extension = extension.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
            if matches!(
                extension.to_ascii_lowercase().as_str(),
                "mp3" | "wav" | "wave" | "flac" | "ogg" | "m4a"
            ) {
                return Some(extension.to_owned());
            }
        }
    }
    let content_type = content_type?.to_ascii_lowercase();
    Some(
        match content_type.split(';').next().unwrap_or_default().trim() {
            "audio/mpeg" | "audio/mp3" => "mp3",
            "audio/wav" | "audio/wave" | "audio/x-wav" => "wav",
            "audio/flac" | "audio/x-flac" => "flac",
            "audio/ogg" | "application/ogg" => "ogg",
            "audio/mp4" | "audio/x-m4a" => "m4a",
            _ => return None,
        }
        .to_owned(),
    )
}

fn extract_media_url(html: &str) -> Option<String> {
    // The page formats used by Suno and common CDN wrappers expose either
    // OpenGraph audio or a JSON audio_url/audioUrl field.
    for tag in html.split('<') {
        let tag = tag.split('>').next().unwrap_or_default();
        if !tag.to_ascii_lowercase().starts_with("meta ") {
            continue;
        }
        let property =
            extract_attribute(tag, "property").or_else(|| extract_attribute(tag, "name"));
        if property.is_some_and(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "og:audio" | "og:audio:url" | "og:audio:secure_url"
            )
        }) {
            if let Some(content) = extract_attribute(tag, "content") {
                let value = decode_url_escapes(&content);
                if validate_url(&value).is_ok() {
                    return Some(value);
                }
            }
        }
    }
    let lower = html.to_ascii_lowercase();
    for marker in ["\"audio_url\"", "\"audioUrl\""] {
        let Some(index) = lower.find(&marker.to_ascii_lowercase()) else {
            continue;
        };
        let tail = &html[index + marker.len()..];
        let Some(value) = extract_quoted_value(tail) else {
            continue;
        };
        let value = decode_url_escapes(&value);
        if value.starts_with("http://") || value.starts_with("https://") {
            return Some(value);
        }
    }
    None
}

fn extract_attribute(input: &str, attribute: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let name_index = lower.find(attribute)?;
    let tail = input[name_index + attribute.len()..].trim_start();
    let tail = tail.strip_prefix('=')?.trim_start();
    let index = input.len() - tail.len();
    let bytes = input.as_bytes();
    let quote = *bytes.get(index)?;
    if quote != b'\'' && quote != b'\"' {
        return None;
    }
    let end = input[index + 1..].find(quote as char)?;
    Some(input[index + 1..index + 1 + end].to_owned())
}

fn extract_quoted_value(input: &str) -> Option<String> {
    let colon = input.find(':')?;
    let remainder = input[colon + 1..].trim_start();
    let quote = remainder.as_bytes().first().copied()?;
    if quote != b'\'' && quote != b'\"' {
        return None;
    }
    let end = remainder[1..].find(quote as char)?;
    Some(remainder[1..1 + end].to_owned())
}

fn decode_url_escapes(value: &str) -> String {
    value
        .replace("\\/", "/")
        .replace("\\u0026", "&")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::wav;
    use std::{io::Write, net::TcpListener, thread};

    #[test]
    fn sidecar_path_replaces_any_extension() {
        assert_eq!(
            sidecar_path(Path::new("songs/track.MP3")),
            PathBuf::from("songs/track.lrc")
        );
        assert_eq!(
            sidecar_path(Path::new("songs/track")),
            PathBuf::from("songs/track.lrc")
        );
    }

    #[test]
    fn lrc_sidecar_is_loaded_as_utf8() {
        let root = std::env::temp_dir().join(format!("fc-audio-source-{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let audio_path = root.join("track.wav");
        let lrc_path = root.join("track.lrc");
        fs::write(&audio_path, wav(48_000, 1, 100)).expect("write fixture");
        fs::write(&lrc_path, "[00:00.00]hello\n").expect("write lrc");
        let loaded = load_file(&audio_path).expect("load fixture");
        assert_eq!(loaded.lrc.as_deref(), Some("[00:00.00]hello\n"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn media_metadata_and_url_validation_are_bounded() {
        let html =
            r#"<meta property="og:audio" content="https:\/\/cdn.example\/song.mp3?x=1&amp;y=2">"#;
        assert_eq!(
            extract_media_url(html).as_deref(),
            Some("https://cdn.example/song.mp3?x=1&y=2")
        );
        let json = r#"{"audio_url":"https://cdn.example/song.mp3"}"#;
        assert_eq!(
            extract_media_url(json).as_deref(),
            Some("https://cdn.example/song.mp3")
        );
        assert!(validate_url("file:///tmp/song.wav").is_err());
        assert!(validate_url("https://example.com/song.wav").is_ok());
        let reversed = r#"<meta content='https://cdn.example/a.mp3' property = 'og:audio:url'>"#;
        assert_eq!(
            extract_media_url(reversed).as_deref(),
            Some("https://cdn.example/a.mp3")
        );
    }

    #[test]
    fn local_http_media_page_resolves_and_decodes() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server");
        let address = listener.local_addr().expect("server address");
        let handle = thread::spawn(move || {
            let audio_url = format!("http://{address}/track.wav");
            for request in 0..2 {
                let (mut connection, _) = listener.accept().expect("test request");
                connection
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .expect("timeout");
                let mut request_bytes = [0_u8; 2048];
                let _ = connection.read(&mut request_bytes).expect("read request");
                let (content_type, bytes) = if request == 0 {
                    (
                        "text/html",
                        format!(r#"<meta property="og:audio" content="{audio_url}">"#).into_bytes(),
                    )
                } else {
                    ("audio/wav", wav(48_000, 2, 480))
                };
                write!(connection, "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).expect("headers");
                connection.write_all(&bytes).expect("body");
            }
        });
        let track = load_url(&format!("http://{address}/song/id")).expect("resolved track");
        handle.join().expect("server");
        assert_eq!(track.audio.frames(), 480);
        assert_eq!(track.source, format!("http://{address}/track.wav"));
        assert!(track.lrc.is_none());
    }

    #[test]
    fn oversized_http_download_is_rejected_before_body_allocation() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server");
        let address = listener.local_addr().expect("server address");
        let handle = thread::spawn(move || {
            let (mut connection, _) = listener.accept().expect("test request");
            let mut request_bytes = [0_u8; 2048];
            let _ = connection.read(&mut request_bytes).expect("read request");
            write!(connection, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", MAX_DOWNLOAD_BYTES + 1).expect("headers");
        });
        let error = load_url(&format!("http://{address}/track.wav")).expect_err("download bound");
        handle.join().expect("server");
        assert_eq!(error.code, "audio_http");
        assert!(error.message.contains("exceeds"));
    }
}
