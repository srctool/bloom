// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Text subtitles as WebVTT (FR-19): SRT, ASS/SSA and the text tracks inside MKV and MP4 become
//! cues the viewer draws over the picture. Pictures (PGS, VobSub) are not text: a transcode
//! burns them in (`Transcode::burn`).
//!
//! FFmpeg reads the track out of the file (`extract_args`) as SRT, or as ASS when the track is
//! ASS, so its own conversion handles MP4's `mov_text`, WebVTT and the rest; this module turns
//! what it printed into WebVTT, removing styling a plain caption layer can't show and escaping
//! what WebVTT treats as markup. Pure: text in, text out.

use std::fmt::Write;
use std::path::Path;

/// What FFmpeg prints a track as, and so how it is converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Srt,
    Ass,
}

/// How a text subtitle codec (by `ffprobe`'s name) is read out of the file; `None` for a picture
/// or a codec that isn't text.
#[must_use]
pub fn source_of(codec: &str) -> Option<Source> {
    match codec {
        "ass" | "ssa" => Some(Source::Ass),
        "subrip" | "srt" | "mov_text" | "webvtt" | "text" | "microdvd" | "subviewer"
        | "subviewer1" | "sami" | "realtext" | "jacosub" | "mpl2" | "vplayer" | "stl"
        | "eia_608" => Some(Source::Srt),
        _ => None,
    }
}

/// The arguments that print subtitle stream `index` of `path` on stdout: ASS for an ASS track,
/// SRT for every other text track.
#[must_use]
pub fn extract_args(path: &Path, index: u32, source: Source) -> Vec<String> {
    let format = match source {
        Source::Srt => "srt",
        Source::Ass => "ass",
    };
    [
        "-v",
        "error",
        "-nostdin",
        "-i",
        &path.to_string_lossy(),
        "-map",
        &format!("0:{index}"),
        "-f",
        format,
        "pipe:1",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect()
}

/// The WebVTT of what FFmpeg printed.
#[must_use]
pub fn to_vtt(source: Source, text: &str) -> String {
    match source {
        Source::Srt => srt_to_vtt(text),
        Source::Ass => ass_to_vtt(text),
    }
}

/// The columns of a `Dialogue` line when the file has no `Format` line.
const DEFAULT_FIELDS: [&str; 10] = [
    "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect", "text",
];

const HEADER: &str = "WEBVTT\n\n";

/// SRT to WebVTT: the comma in a timestamp becomes a dot, the cue numbers go, `<i>`, `<b>` and
/// `<u>` stay, other tags and `{\an8}`-style overrides are removed, and `&` and `<` in the text
/// are escaped.
#[must_use]
pub fn srt_to_vtt(srt: &str) -> String {
    let normal = srt
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut vtt = String::from(HEADER);
    for block in normal.split("\n\n") {
        let mut lines = block
            .lines()
            .map(str::trim_end)
            .skip_while(|line| line.is_empty());
        let Some(mut first) = lines.next() else {
            continue;
        };
        // The cue number is the line before the timing; a block may also start at the timing.
        if !first.contains("-->") {
            let Some(next) = lines.next() else { continue };
            first = next;
        }
        let Some((start, end)) = first.split_once("-->") else {
            continue;
        };
        let (Some(start), Some(end)) = (
            timestamp(start),
            timestamp(end.split_whitespace().next().unwrap_or("")),
        ) else {
            continue;
        };
        let body: Vec<String> = lines
            .map(|line| clean(line, Markup::Html))
            .filter(|line| !line.is_empty())
            .collect();
        if body.is_empty() {
            continue;
        }
        let _ = write!(vtt, "{start} --> {end}\n{}\n\n", body.join("\n"));
    }
    vtt
}

/// `00:01:02,5` or `1:02.500` as `00:01:02.500`; `None` if it isn't a time.
fn timestamp(text: &str) -> Option<String> {
    let text = text.trim().replace(',', ".");
    let (clock, fraction) = text.split_once('.').unwrap_or((&text, "0"));
    if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut parts = clock.split(':').map(|part| part.trim().parse::<u32>());
    let mut numbers = Vec::new();
    for part in &mut parts {
        numbers.push(part.ok()?);
    }
    let (hours, minutes, seconds) = match numbers.as_slice() {
        [h, m, s] => (*h, *m, *s),
        [m, s] => (0, *m, *s),
        _ => return None,
    };
    let millis: String = format!("{fraction:0<3}").chars().take(3).collect();
    Some(format!("{hours:02}:{minutes:02}:{seconds:02}.{millis}"))
}

/// Whether `<…>` in the text is markup (SRT's `<i>`) or just characters (ASS has no such tags).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Markup {
    Html,
    Plain,
}

/// One line of cue text made safe for WebVTT. Text between `{` and `}` (ASS overrides that leak
/// into SRT) is dropped; in `Markup::Html`, `<i>`, `<b>` and `<u>` stay and every other tag goes.
fn clean(line: &str, markup: Markup) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                // An override block: skip to its end, or keep the brace if there is none.
                let rest: String = chars.clone().collect();
                if let Some(close) = rest.find('}') {
                    for _ in 0..=rest[..close].chars().count() {
                        chars.next();
                    }
                } else {
                    out.push('{');
                }
            }
            '<' => {
                let rest: String = chars.clone().collect();
                match rest.find('>') {
                    Some(close) if markup == Markup::Html && is_tag(&rest[..close]) => {
                        let tag = rest[..close].trim().to_ascii_lowercase();
                        if matches!(tag.as_str(), "i" | "b" | "u" | "/i" | "/b" | "/u") {
                            let _ = write!(out, "<{tag}>");
                        }
                        for _ in 0..=rest[..close].chars().count() {
                            chars.next();
                        }
                    }
                    _ => out.push_str("&lt;"),
                }
            }
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            other => out.push(other),
        }
    }
    out.trim().to_owned()
}

/// Whether the text between `<` and `>` looks like an HTML tag (`i`, `/b`, `font color="red"`),
/// as opposed to "<3" or "a < b > c".
fn is_tag(inner: &str) -> bool {
    let name = inner
        .trim_start_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or("");
    !name.is_empty()
        && name.len() <= 8
        && name.chars().all(|c| c.is_ascii_alphabetic())
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
}

/// ASS/SSA to WebVTT: the `Dialogue` lines of `[Events]` become cues; styles, positioning,
/// colours and every `{\…}` override are dropped, `\N` is a line break and `\h` a space.
/// `Comment` lines and empty cues are skipped.
#[must_use]
pub fn ass_to_vtt(ass: &str) -> String {
    let normal = ass
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut fields: Vec<String> = Vec::new();
    let mut in_events = false;
    let mut vtt = String::from(HEADER);
    for line in normal.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_events = line.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(format) = line.strip_prefix("Format:") {
            fields = format
                .split(',')
                .map(|name| name.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        let Some(dialogue) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        if fields.is_empty() {
            fields = DEFAULT_FIELDS
                .iter()
                .map(|name| (*name).to_owned())
                .collect();
        }
        let fields_count = fields.len();
        // The text is the last field and may contain commas.
        let values: Vec<&str> = dialogue.trim_start().splitn(fields_count, ',').collect();
        let at = |name: &str, default: usize| {
            fields
                .iter()
                .position(|field| field == name)
                .unwrap_or(default)
        };
        let (Some(start), Some(end), Some(text)) = (
            values.get(at("start", 1)).and_then(|t| ass_time(t)),
            values.get(at("end", 2)).and_then(|t| ass_time(t)),
            values.get(at("text", 9)),
        ) else {
            continue;
        };
        let text = text
            .replace("\\N", "\n")
            .replace("\\n", "\n")
            .replace("\\h", " ");
        let body: Vec<String> = text
            .lines()
            .map(|line| clean(line, Markup::Plain))
            .filter(|line| !line.is_empty())
            .collect();
        if body.is_empty() {
            continue;
        }
        let _ = write!(vtt, "{start} --> {end}\n{}\n\n", body.join("\n"));
    }
    vtt
}

/// `0:01:02.50` (centiseconds) as `00:01:02.500`.
fn ass_time(text: &str) -> Option<String> {
    timestamp(text)
}
