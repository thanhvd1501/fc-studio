use project_schema::{AppError, LyricDocument, LyricFormat, LyricLine, LyricWord};
fn err(message: &str) -> AppError {
    AppError::new("lyrics", message)
}
fn timestamp(value: &str) -> Result<u32, AppError> {
    let normalized = value.replace(',', ".");
    let parts: Vec<_> = normalized.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return Err(err("Expected mm:ss.xxx or hh:mm:ss,xxx"));
    }
    let number = |s: &str| s.parse::<u64>().map_err(|_| err("Invalid timestamp"));
    let sec: Vec<_> = parts[parts.len() - 1].split('.').collect();
    if sec.len() > 2 {
        return Err(err("Invalid seconds"));
    }
    let seconds = number(sec[0])?;
    let fraction = if sec.len() == 2 {
        if sec[1].is_empty() || sec[1].len() > 3 {
            return Err(err("Use 1 to 3 fractional digits"));
        }
        number(sec[1])? * 10u64.pow(3 - sec[1].len() as u32)
    } else {
        0
    };
    let minutes = number(parts[parts.len() - 2])?;
    if seconds >= 60 || (parts.len() == 3 && minutes >= 60) {
        return Err(err("Timestamp component out of range"));
    }
    let hours = if parts.len() == 3 {
        number(parts[0])?
    } else {
        0
    };
    let ms = hours
        .checked_mul(3_600_000)
        .and_then(|v| minutes.checked_mul(60_000).and_then(|m| v.checked_add(m)))
        .and_then(|v| v.checked_add(seconds * 1000 + fraction))
        .ok_or_else(|| err("Timestamp overflow"))?;
    u32::try_from(ms).map_err(|_| err("Timestamp exceeds project range"))
}
pub fn validate(doc: &LyricDocument) -> Result<(), AppError> {
    doc.validate()
}
pub fn parse(source: &str, format: LyricFormat) -> Result<LyricDocument, AppError> {
    let source = source.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut doc = LyricDocument {
        source_format: format,
        ..Default::default()
    };
    match format {
        LyricFormat::Srt => {
            let mut lines = source.lines().peekable();
            while let Some(first) = lines.next() {
                if first.trim().is_empty() {
                    continue;
                }
                let timing = if first.contains("-->") {
                    first
                } else {
                    first
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| err("Invalid SRT cue number"))?;
                    lines.next().ok_or_else(|| err("Missing SRT timing"))?
                };
                let (start, end) = timing
                    .split_once("-->")
                    .ok_or_else(|| err("Missing SRT arrow"))?;
                let mut text = Vec::new();
                while let Some(line) = lines.next_if(|line| !line.trim().is_empty()) {
                    text.push(line);
                }
                doc.lines.push(LyricLine {
                    id: format!("lyric-{}", doc.lines.len()),
                    start_ms: timestamp(start.trim())?,
                    end_ms: timestamp(end.trim())?,
                    text: text.join("\n"),
                    words: vec![],
                });
            }
        }
        LyricFormat::EnhancedLrc | LyricFormat::Lrc => {
            let mut offset = 0i64;
            for row in source.lines().map(str::trim).filter(|s| !s.is_empty()) {
                if let Some(value) = row
                    .strip_prefix("[offset:")
                    .and_then(|s| s.strip_suffix(']'))
                {
                    offset = value.parse().map_err(|_| err("Invalid LRC offset"))?;
                    continue;
                }
                if ["[ar:", "[ti:", "[al:", "[by:", "[length:", "[re:", "[ve:"]
                    .iter()
                    .any(|p| row.starts_with(p))
                {
                    continue;
                }
                let mut rest = row;
                let mut starts = vec![];
                while rest.starts_with('[') {
                    let close = rest
                        .find(']')
                        .ok_or_else(|| err("Unclosed LRC timestamp"))?;
                    starts.push(timestamp(&rest[1..close])?);
                    rest = &rest[close + 1..];
                }
                if starts.is_empty() {
                    return Err(err("LRC line has no timestamp"));
                }
                let (text, words, end_ms) = lrc_content(rest, starts[0])?;
                if starts.len() > 1 && !words.is_empty() {
                    return Err(err("Repeated timestamps with enhanced words are ambiguous"));
                }
                for start_ms in starts {
                    doc.lines.push(LyricLine {
                        id: String::new(),
                        start_ms,
                        end_ms: end_ms.unwrap_or(0),
                        text: text.clone(),
                        words: words.clone(),
                    });
                }
            }
            doc.lines.sort_by_key(|l| l.start_ms);
            for i in 0..doc.lines.len() {
                let start = doc.lines[i].start_ms;
                let next = doc.lines.partition_point(|line| line.start_ms <= start);
                let inferred_end = doc.lines.get(next).map(|next| next.start_ms);
                let line = &mut doc.lines[i];
                if line.end_ms == 0 {
                    let last_start = line.words.last().map_or(start, |word| word.start_ms);
                    line.end_ms = inferred_end.unwrap_or_else(|| last_start.saturating_add(5000));
                }
                if let Some(last) = line.words.last_mut() {
                    if last.end_ms == 0 {
                        last.end_ms = line.end_ms;
                    }
                }
            }
            let shift = |t: u32| -> Result<u32, AppError> {
                u32::try_from(
                    i64::from(t)
                        .checked_add(offset)
                        .ok_or_else(|| err("Offset overflow"))?,
                )
                .map_err(|_| err("Offset places cue outside project range"))
            };
            for (i, line) in doc.lines.iter_mut().enumerate() {
                line.id = format!("lyric-{i}");
                line.start_ms = shift(line.start_ms)?;
                line.end_ms = shift(line.end_ms)?;
                for word in &mut line.words {
                    word.start_ms = shift(word.start_ms)?;
                    word.end_ms = shift(word.end_ms)?;
                }
            }
        }
        LyricFormat::PlainText => {
            for (i, text) in source.lines().enumerate() {
                let end_ms = u32::try_from(i + 1)
                    .ok()
                    .and_then(|n| n.checked_mul(5000))
                    .ok_or_else(|| err("Plain text exceeds project duration"))?;
                doc.lines.push(LyricLine {
                    id: format!("lyric-{i}"),
                    start_ms: end_ms - 5000,
                    end_ms,
                    text: text.into(),
                    words: vec![],
                });
            }
        }
    }
    validate(&doc)?;
    Ok(doc)
}
/// Untagged text before the first inline tag begins at the line start. Adjacent
/// tags delimit a silent gap, including a gap after the final sung word.
fn lrc_content(
    mut rest: &str,
    start: u32,
) -> Result<(String, Vec<LyricWord>, Option<u32>), AppError> {
    if !rest.contains('<') {
        return Ok((rest.into(), Vec::new(), None));
    }
    let mut words = Vec::<LyricWord>::new();
    let mut text = String::new();
    let mut at = start;
    loop {
        let next = rest.find('<').unwrap_or(rest.len());
        let part = &rest[..next];
        if !part.is_empty() {
            text.push_str(part);
            words.push(LyricWord {
                text: part.into(),
                start_ms: at,
                end_ms: 0,
                progress: 0.,
            });
        }
        rest = &rest[next..];
        if rest.is_empty() {
            return Ok((text, words, None));
        }
        let close = rest
            .find('>')
            .ok_or_else(|| err("Unclosed word timestamp"))?;
        let mark = timestamp(&rest[1..close])?;
        if mark < at || (!part.is_empty() && mark == at) {
            return Err(err("Word timestamps must increase"));
        }
        if !part.is_empty() {
            if let Some(word) = words.last_mut() {
                word.end_ms = mark;
            }
        }
        at = mark;
        rest = &rest[close + 1..];
        if rest.is_empty() {
            if at <= start {
                return Err(err("Line end must follow line start"));
            }
            return Ok((text, words, Some(at)));
        }
    }
}
fn stamp(ms: u32, srt: bool) -> String {
    if srt {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    } else {
        format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
    }
}
pub fn serialize(doc: &LyricDocument, format: LyricFormat) -> Result<String, AppError> {
    validate(doc)?;
    let mut out = String::new();
    for (i, l) in doc.lines.iter().enumerate() {
        match format {
            LyricFormat::Srt => out.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                stamp(l.start_ms, true),
                stamp(l.end_ms, true),
                l.text
            )),
            LyricFormat::PlainText => out.push_str(&format!("{}\n", l.text)),
            LyricFormat::Lrc => out.push_str(&format!(
                "[{}]{}\n",
                stamp(l.start_ms, false),
                l.text.replace('\n', " ")
            )),
            LyricFormat::EnhancedLrc => {
                out.push_str(&format!("[{}]", stamp(l.start_ms, false)));
                if l.words.is_empty() {
                    out.push_str(&format!(
                        "<{}>{}<{}>",
                        stamp(l.start_ms, false),
                        l.text.replace('\n', " "),
                        stamp(l.end_ms, false)
                    ));
                } else {
                    let ranges = l.word_ranges()?;
                    for (j, w) in l.words.iter().enumerate() {
                        let start = if j == 0 { 0 } else { ranges[j].0 };
                        let end = ranges.get(j + 1).map_or(l.text.len(), |r| r.0);
                        out.push_str(&format!(
                            "<{}>{}",
                            stamp(w.start_ms, false),
                            l.text[start..end].replace('\n', " ")
                        ));
                        if l.words.get(j + 1).map_or(l.end_ms, |next| next.start_ms) > w.end_ms {
                            out.push_str(&format!("<{}>", stamp(w.end_ms, false)));
                        }
                    }
                    out.push_str(&format!("<{}>", stamp(l.end_ms, false)));
                }
                out.push('\n');
            }
        }
    }
    Ok(out)
}
