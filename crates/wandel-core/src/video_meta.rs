//! Lossless single & bulk video metadata, AI provenance & chapter marker studio.
//!
//! Uses `ffprobe` for reading and `ffmpeg -c copy` + `FFMETADATA1` for atomic,
//! zero-re-encode writing across MP4, MOV, MKV, and WebM containers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::audio_tags::FieldPatch;
use crate::error::{Result, WandelError};
use crate::image_meta::DigitalSourceType;
use crate::settings::CustomMetadataTag;

/// A clickable chapter marker inside a video container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoChapter {
    pub start_secs: f64,
    pub end_secs: f64,
    pub title: String,
}

/// Complete container metadata, AI provenance & chapter list for a single video.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetaInfo {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub date: Option<String>,
    pub genre: Option<String>,
    pub comment: Option<String>,
    pub description: Option<String>,
    pub copyright: Option<String>,
    pub encoder: Option<String>,
    pub digital_source_type: DigitalSourceType,
    pub ai_generator: Option<String>,
    pub ai_model: Option<String>,
    pub ai_prompt: Option<String>,
    pub chapters: Vec<VideoChapter>,
    #[serde(default)]
    pub custom_tags: Vec<CustomMetadataTag>,
}

/// Tri-state metadata & chapter patch applied losslessly to 1 or N videos in parallel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetaPatch {
    #[serde(default)]
    pub title: FieldPatch<String>,
    #[serde(default)]
    pub artist: FieldPatch<String>,
    #[serde(default)]
    pub album: FieldPatch<String>,
    #[serde(default)]
    pub date: FieldPatch<String>,
    #[serde(default)]
    pub genre: FieldPatch<String>,
    #[serde(default)]
    pub comment: FieldPatch<String>,
    #[serde(default)]
    pub description: FieldPatch<String>,
    #[serde(default)]
    pub copyright: FieldPatch<String>,
    #[serde(default)]
    pub digital_source_type: FieldPatch<DigitalSourceType>,
    #[serde(default)]
    pub ai_generator: FieldPatch<String>,
    #[serde(default)]
    pub ai_model: FieldPatch<String>,
    #[serde(default)]
    pub ai_prompt: FieldPatch<String>,
    #[serde(default)]
    pub chapters: FieldPatch<Vec<VideoChapter>>,
    #[serde(default)]
    pub custom_tags: FieldPatch<Vec<CustomMetadataTag>>,
}

/// Result summary for batch video metadata mutations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchVideoMetaResult {
    pub updated: usize,
    pub failed: Vec<(String, String)>,
}

fn hide_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

fn lookup_ci(tags: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for target in keys {
        for (k, v) in tags {
            if k.eq_ignore_ascii_case(target) {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

/// Parse YouTube-style timestamp chapter lines (e.g. `00:00 Intro`, `1:25 Demo`, `01:02:10 Q&A`).
pub fn parse_youtube_chapters(text: &str, duration_secs: f64) -> Vec<VideoChapter> {
    let mut raw: Vec<(f64, String)> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let ts = parts.next().unwrap_or("").trim();
        let title = parts
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches(['-', ':', '|'])
            .trim();
        if let Some(secs) = parse_timestamp_secs(ts) {
            let label = if title.is_empty() {
                format!("Chapter {}", raw.len() + 1)
            } else {
                title.to_string()
            };
            raw.push((secs, label));
        }
    }
    raw.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut chapters = Vec::with_capacity(raw.len());
    for i in 0..raw.len() {
        let start = raw[i].0.max(0.0);
        let end = if i + 1 < raw.len() {
            raw[i + 1].0.max(start + 0.1)
        } else {
            duration_secs.max(start + 1.0)
        };
        chapters.push(VideoChapter {
            start_secs: start,
            end_secs: end,
            title: raw[i].1.clone(),
        });
    }
    chapters
}

fn parse_timestamp_secs(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        2 => {
            let m: f64 = parts[0].parse().ok()?;
            let sec: f64 = parts[1].parse().ok()?;
            Some(m * 60.0 + sec)
        }
        3 => {
            let h: f64 = parts[0].parse().ok()?;
            let m: f64 = parts[1].parse().ok()?;
            let sec: f64 = parts[2].parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        _ => None,
    }
}

/// Format chapters as YouTube-compatible timestamp lines (`MM:SS Title` or `HH:MM:SS Title`).
pub fn format_youtube_chapters(chapters: &[VideoChapter]) -> String {
    let use_hours = chapters.iter().any(|c| c.start_secs >= 3600.0);
    chapters
        .iter()
        .map(|c| {
            let total = c.start_secs.max(0.0).floor() as u64;
            let h = total / 3600;
            let m = (total % 3600) / 60;
            let s = total % 60;
            if use_hours {
                format!("{:02}:{:02}:{:02} {}", h, m, s, c.title)
            } else {
                format!("{:02}:{:02} {}", m, s, c.title)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Read container metadata, AI provenance tags, and chapter markers from a single video via `ffprobe`.
pub fn read_video_meta(path: &Path, ffprobe_path: &Path) -> Result<VideoMetaInfo> {
    if !path.exists() {
        return Err(WandelError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Video not found: {}", path.display()),
        )));
    }
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video")
        .to_string();

    let mut cmd = Command::new(ffprobe_path);
    hide_window(&mut cmd);
    let out = cmd
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            "-show_chapters",
        ])
        .arg(path)
        .output()
        .map_err(|e| WandelError::FfmpegFailed(format!("ffprobe failed: {}", e)))?;

    if !out.status.success() {
        return Err(WandelError::FfmpegFailed(format!(
            "ffprobe exited with error for {}",
            path.display()
        )));
    }

    let val: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| WandelError::FfmpegFailed(format!("Invalid ffprobe JSON: {}", e)))?;

    let format_obj = val.get("format");
    let duration_secs = format_obj
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "VIDEO".to_string());

    let mut width = 0u32;
    let mut height = 0u32;
    if let Some(streams) = val.get("streams").and_then(|s| s.as_array()) {
        for st in streams {
            if st.get("codec_type").and_then(|c| c.as_str()) == Some("video") {
                width = st.get("width").and_then(|w| w.as_u64()).unwrap_or(0) as u32;
                height = st.get("height").and_then(|h| h.as_u64()).unwrap_or(0) as u32;
                break;
            }
        }
    }

    let mut tags: HashMap<String, String> = HashMap::new();
    if let Some(tag_map) = format_obj
        .and_then(|f| f.get("tags"))
        .and_then(|t| t.as_object())
    {
        for (k, v) in tag_map {
            if let Some(s) = v.as_str() {
                tags.insert(k.clone(), s.to_string());
            }
        }
    }

    let mut chapters = Vec::new();
    if let Some(ch_arr) = val.get("chapters").and_then(|c| c.as_array()) {
        for ch in ch_arr {
            let start = ch
                .get("start_time")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            let end = ch
                .get("end_time")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(start);
            let title = ch
                .get("tags")
                .and_then(|t| t.get("title"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            chapters.push(VideoChapter {
                start_secs: start,
                end_secs: end,
                title,
            });
        }
    }

    let dst = lookup_ci(&tags, &["digital_source_type", "ai_source_type"])
        .map(|s| DigitalSourceType::from_iptc_uri(&s))
        .unwrap_or(DigitalSourceType::Unspecified);

    const STANDARD_KEYS: &[&str] = &[
        "title",
        "artist",
        "author",
        "album",
        "show",
        "date",
        "year",
        "creation_time",
        "genre",
        "comment",
        "description",
        "synopsis",
        "copyright",
        "encoder",
        "major_brand",
        "minor_version",
        "compatible_brands",
        "digital_source_type",
        "ai_source_type",
        "ai_generator",
        "ai_model",
        "ai_prompt",
    ];
    let mut custom_tags: Vec<CustomMetadataTag> = tags
        .iter()
        .filter(|(k, v)| {
            !v.trim().is_empty()
                && !STANDARD_KEYS
                    .iter()
                    .any(|std_k| k.eq_ignore_ascii_case(std_k))
        })
        .map(|(k, v)| CustomMetadataTag {
            key: k.clone(),
            value: v.trim().to_string(),
        })
        .collect();
    custom_tags.sort_by(|a, b| a.key.cmp(&b.key));

    Ok(VideoMetaInfo {
        path: path.to_string_lossy().into_owned(),
        file_name,
        format,
        duration_secs,
        width,
        height,
        size_bytes,
        title: lookup_ci(&tags, &["title"]),
        artist: lookup_ci(&tags, &["artist", "author"]),
        album: lookup_ci(&tags, &["album", "show"]),
        date: lookup_ci(&tags, &["date", "year", "creation_time"]),
        genre: lookup_ci(&tags, &["genre"]),
        comment: lookup_ci(&tags, &["comment"]),
        description: lookup_ci(&tags, &["description", "synopsis"]),
        copyright: lookup_ci(&tags, &["copyright"]),
        encoder: lookup_ci(&tags, &["encoder"]),
        digital_source_type: dst,
        ai_generator: lookup_ci(&tags, &["ai_generator"]),
        ai_model: lookup_ci(&tags, &["ai_model"]),
        ai_prompt: lookup_ci(&tags, &["ai_prompt"]),
        chapters,
        custom_tags,
    })
}

/// Read metadata for N videos in parallel.
pub fn read_video_meta_batch(paths: &[PathBuf], ffprobe_path: &Path) -> Vec<VideoMetaInfo> {
    paths
        .par_iter()
        .filter_map(|p| read_video_meta(p, ffprobe_path).ok())
        .collect()
}

fn escape_ffmetadata(val: &str) -> String {
    let mut out = String::with_capacity(val.len() + 8);
    for ch in val.chars() {
        match ch {
            '=' | ';' | '#' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' => {
                out.push_str("\\\n");
            }
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn build_ffmetadata_file(info: &VideoMetaInfo) -> String {
    let mut out = String::from(";FFMETADATA1\n");
    let push_opt = |buf: &mut String, key: &str, val: &Option<String>| {
        if let Some(v) = val {
            if !v.trim().is_empty() {
                buf.push_str(key);
                buf.push('=');
                buf.push_str(&escape_ffmetadata(v));
                buf.push('\n');
            }
        }
    };

    push_opt(&mut out, "title", &info.title);
    push_opt(&mut out, "artist", &info.artist);
    push_opt(&mut out, "album", &info.album);
    push_opt(&mut out, "date", &info.date);
    push_opt(&mut out, "genre", &info.genre);
    push_opt(&mut out, "comment", &info.comment);
    push_opt(&mut out, "description", &info.description);
    push_opt(&mut out, "copyright", &info.copyright);
    if info.digital_source_type != DigitalSourceType::Unspecified {
        out.push_str("digital_source_type=");
        out.push_str(info.digital_source_type.as_str());
        out.push('\n');
    }
    push_opt(&mut out, "ai_generator", &info.ai_generator);
    push_opt(&mut out, "ai_model", &info.ai_model);
    push_opt(&mut out, "ai_prompt", &info.ai_prompt);
    for ct in &info.custom_tags {
        let k = ct.key.trim();
        let v = ct.value.trim();
        if !k.is_empty() && !v.is_empty() {
            out.push_str(&escape_ffmetadata(k));
            out.push('=');
            out.push_str(&escape_ffmetadata(v));
            out.push('\n');
        }
    }

    for ch in &info.chapters {
        let start_ms = (ch.start_secs.max(0.0) * 1000.0).round() as i64;
        let end_ms = (ch.end_secs.max(ch.start_secs + 0.01) * 1000.0).round() as i64;
        out.push_str("\n[CHAPTER]\nTIMEBASE=1/1000\n");
        out.push_str(&format!("START={}\nEND={}\n", start_ms, end_ms));
        out.push_str("title=");
        out.push_str(&escape_ffmetadata(&ch.title));
        out.push('\n');
    }
    out
}

fn apply_string_patch(slot: &mut Option<String>, patch: &FieldPatch<String>) {
    match patch {
        FieldPatch::Keep => {}
        FieldPatch::Clear => *slot = None,
        FieldPatch::Set(v) => {
            if v.trim().is_empty() {
                *slot = None;
            } else {
                *slot = Some(v.clone());
            }
        }
    }
}

fn write_single_video_meta(
    path: &Path,
    patch: &VideoMetaPatch,
    ffmpeg_path: &Path,
    ffprobe_path: &Path,
) -> Result<()> {
    let mut info = read_video_meta(path, ffprobe_path)?;
    apply_string_patch(&mut info.title, &patch.title);
    apply_string_patch(&mut info.artist, &patch.artist);
    apply_string_patch(&mut info.album, &patch.album);
    apply_string_patch(&mut info.date, &patch.date);
    apply_string_patch(&mut info.genre, &patch.genre);
    apply_string_patch(&mut info.comment, &patch.comment);
    apply_string_patch(&mut info.description, &patch.description);
    apply_string_patch(&mut info.copyright, &patch.copyright);
    match &patch.digital_source_type {
        FieldPatch::Keep => {}
        FieldPatch::Clear => info.digital_source_type = DigitalSourceType::Unspecified,
        FieldPatch::Set(v) => info.digital_source_type = *v,
    }
    apply_string_patch(&mut info.ai_generator, &patch.ai_generator);
    apply_string_patch(&mut info.ai_model, &patch.ai_model);
    apply_string_patch(&mut info.ai_prompt, &patch.ai_prompt);
    match &patch.chapters {
        FieldPatch::Keep => {}
        FieldPatch::Clear => info.chapters.clear(),
        FieldPatch::Set(list) => info.chapters = list.clone(),
    }
    match &patch.custom_tags {
        FieldPatch::Keep => {}
        FieldPatch::Clear => info.custom_tags.clear(),
        FieldPatch::Set(list) => {
            info.custom_tags = list
                .iter()
                .filter(|t| !t.key.trim().is_empty() && !t.value.trim().is_empty())
                .cloned()
                .collect();
        }
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let pid = std::process::id();
    let meta_tmp = parent.join(format!(".{}_{}_ffmeta.txt", stem, pid));
    let out_tmp = parent.join(format!(".{}_{}_wandel_tmp.{}", stem, pid, ext));

    let ffmeta_content = build_ffmetadata_file(&info);
    std::fs::write(&meta_tmp, ffmeta_content)?;

    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-i"])
        .arg(&meta_tmp)
        .args([
            "-map",
            "0",
            "-map_metadata",
            "1",
            "-map_chapters",
            "1",
            "-c",
            "copy",
        ]);
    if ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("mov") {
        cmd.args(["-movflags", "use_metadata_tags+faststart"]);
    }
    cmd.arg(&out_tmp);

    let out = cmd.output();
    let _ = std::fs::remove_file(&meta_tmp);

    let out = out.map_err(|e| WandelError::FfmpegFailed(format!("ffmpeg failed: {}", e)))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&out_tmp);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(WandelError::FfmpegFailed(format!(
            "Lossless video metadata write failed: {}",
            stderr.trim()
        )));
    }

    std::fs::rename(&out_tmp, path)?;
    Ok(())
}

/// Losslessly apply a tri-state metadata & chapter patch to 1 or N videos in parallel.
pub fn write_video_meta_batch(
    paths: &[PathBuf],
    patch: &VideoMetaPatch,
    ffmpeg_path: &Path,
    ffprobe_path: &Path,
) -> BatchVideoMetaResult {
    let outcomes: Vec<(String, std::result::Result<(), String>)> = paths
        .par_iter()
        .map(|p| {
            let res = write_single_video_meta(p, patch, ffmpeg_path, ffprobe_path)
                .map_err(|e| e.to_string());
            (p.to_string_lossy().into_owned(), res)
        })
        .collect();

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in outcomes {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e)),
        }
    }
    BatchVideoMetaResult { updated, failed }
}

/// Losslessly strip all container metadata & chapter markers from 1 or N videos.
pub fn strip_video_meta_batch(paths: &[PathBuf], ffmpeg_path: &Path) -> BatchVideoMetaResult {
    let outcomes: Vec<(String, std::result::Result<(), String>)> = paths
        .par_iter()
        .map(|path| {
            let res = (|| -> Result<()> {
                let parent = path.parent().unwrap_or_else(|| Path::new("."));
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
                let out_tmp = parent.join(format!(
                    ".{}_{}_wandel_strip.{}",
                    stem,
                    std::process::id(),
                    ext
                ));
                let mut cmd = Command::new(ffmpeg_path);
                hide_window(&mut cmd);
                cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
                    .arg(path)
                    .args([
                        "-map",
                        "0",
                        "-map_metadata",
                        "-1",
                        "-map_chapters",
                        "-1",
                        "-c",
                        "copy",
                    ]);
                if ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("mov") {
                    cmd.args(["-movflags", "+faststart"]);
                }
                cmd.arg(&out_tmp);
                let out = cmd
                    .output()
                    .map_err(|e| WandelError::FfmpegFailed(format!("ffmpeg failed: {}", e)))?;
                if !out.status.success() {
                    let _ = std::fs::remove_file(&out_tmp);
                    return Err(WandelError::FfmpegFailed(
                        String::from_utf8_lossy(&out.stderr).trim().to_string(),
                    ));
                }
                std::fs::rename(&out_tmp, path)?;
                Ok(())
            })()
            .map_err(|e| e.to_string());
            (path.to_string_lossy().into_owned(), res)
        })
        .collect();

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in outcomes {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e)),
        }
    }
    BatchVideoMetaResult { updated, failed }
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\r' => {}
                other => field.push(other),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Export video metadata of 1 or N files to a CSV spreadsheet.
pub fn export_video_meta_csv(
    paths: &[PathBuf],
    output_csv: &Path,
    ffprobe_path: &Path,
) -> Result<(usize, u64)> {
    let infos = read_video_meta_batch(paths, ffprobe_path);
    let mut csv = String::from(
        "path,title,artist,album,date,genre,comment,description,copyright,digital_source_type,ai_generator,ai_model,ai_prompt\n",
    );
    for info in &infos {
        let cols = [
            info.path.as_str(),
            info.title.as_deref().unwrap_or(""),
            info.artist.as_deref().unwrap_or(""),
            info.album.as_deref().unwrap_or(""),
            info.date.as_deref().unwrap_or(""),
            info.genre.as_deref().unwrap_or(""),
            info.comment.as_deref().unwrap_or(""),
            info.description.as_deref().unwrap_or(""),
            info.copyright.as_deref().unwrap_or(""),
            info.digital_source_type.as_str(),
            info.ai_generator.as_deref().unwrap_or(""),
            info.ai_model.as_deref().unwrap_or(""),
            info.ai_prompt.as_deref().unwrap_or(""),
        ];
        csv.push_str(
            &cols
                .iter()
                .map(|c| csv_escape(c))
                .collect::<Vec<_>>()
                .join(","),
        );
        csv.push('\n');
    }
    std::fs::write(output_csv, csv.as_bytes())?;
    let bytes = std::fs::metadata(output_csv)?.len();
    Ok((infos.len(), bytes))
}

/// Bulk-import edited video metadata from a CSV spreadsheet losslessly.
pub fn import_video_meta_csv(
    csv_path: &Path,
    ffmpeg_path: &Path,
    ffprobe_path: &Path,
) -> Result<BatchVideoMetaResult> {
    let content = std::fs::read_to_string(csv_path)?;
    let rows = parse_csv_rows(&content);
    if rows.len() < 2 {
        return Ok(BatchVideoMetaResult {
            updated: 0,
            failed: Vec::new(),
        });
    }
    let header: Vec<String> = rows[0]
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let idx = |name: &str| header.iter().position(|h| h == name);

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for row in rows.iter().skip(1) {
        let get = |name: &str| -> Option<String> {
            let i = idx(name)?;
            row.get(i).cloned()
        };
        let Some(path_str) = get("path") else {
            continue;
        };
        let path = PathBuf::from(path_str.trim());
        let to_patch = |val: Option<String>| -> FieldPatch<String> {
            match val {
                None => FieldPatch::Keep,
                Some(s) if s.trim().is_empty() => FieldPatch::Clear,
                Some(s) => FieldPatch::Set(s),
            }
        };
        let dst_patch = match get("digital_source_type") {
            None => FieldPatch::Keep,
            Some(s) if s.trim().is_empty() => FieldPatch::Clear,
            Some(s) => FieldPatch::Set(DigitalSourceType::from_iptc_uri(&s)),
        };
        let patch = VideoMetaPatch {
            title: to_patch(get("title")),
            artist: to_patch(get("artist")),
            album: to_patch(get("album")),
            date: to_patch(get("date")),
            genre: to_patch(get("genre")),
            comment: to_patch(get("comment")),
            description: to_patch(get("description")),
            copyright: to_patch(get("copyright")),
            digital_source_type: dst_patch,
            ai_generator: to_patch(get("ai_generator")),
            ai_model: to_patch(get("ai_model")),
            ai_prompt: to_patch(get("ai_prompt")),
            chapters: FieldPatch::Keep,
            custom_tags: FieldPatch::Keep,
        };
        match write_single_video_meta(&path, &patch, ffmpeg_path, ffprobe_path) {
            Ok(()) => updated += 1,
            Err(e) => failed.push((path.to_string_lossy().into_owned(), e.to_string())),
        }
    }
    Ok(BatchVideoMetaResult { updated, failed })
}
