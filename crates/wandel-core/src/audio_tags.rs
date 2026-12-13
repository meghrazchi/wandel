//! Pure-Rust lossless single & bulk audio metadata tagger powered by `lofty`.
//!
//! Supports MP3 (ID3v1/ID3v2.3/ID3v2.4), FLAC (Vorbis Comments), M4A/MP4/AAC (iTunes atoms),
//! OGG Vorbis, Opus, WAV (RIFF/ID3), and AIFF with zero audio re-encoding.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::{Accessor, AudioFile, ItemKey, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Tag;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::{Result, WandelError};
use crate::settings::CustomMetadataTag;

/// Full metadata + technical summary of a single audio file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTagInfo {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub tag_types: Vec<String>,
    pub duration_secs: f64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub comment: Option<String>,
    pub bpm: Option<u32>,
    pub lyrics: Option<String>,
    #[serde(default)]
    pub copyright: Option<String>,
    #[serde(default)]
    pub encoded_by: Option<String>,
    #[serde(default)]
    pub custom_tags: Vec<CustomMetadataTag>,
    pub has_cover: bool,
    pub cover_mime: Option<String>,
    pub cover_bytes: usize,
    pub cover_data_url: Option<String>,
}

/// Tri-state field update semantics for safe single & bulk editing (Kid3 pattern).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "op", content = "value", rename_all = "snake_case")]
pub enum FieldPatch<T> {
    #[default]
    Keep,
    Set(T),
    Clear,
}

/// Tri-state cover art update semantics for single & bulk editing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "op", content = "value", rename_all = "snake_case")]
pub enum CoverPatch {
    #[default]
    Keep,
    SetPath(PathBuf),
    Clear,
}

/// Bulk text cleanup transforms applied to string tag fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagTextTransform {
    #[default]
    None,
    TitleCase,
    Uppercase,
    Lowercase,
    Trim,
    UnderscoresToSpaces,
}

/// Patch object applied to 1 or N audio files in parallel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTagPatch {
    #[serde(default)]
    pub title: FieldPatch<String>,
    #[serde(default)]
    pub artist: FieldPatch<String>,
    #[serde(default)]
    pub album: FieldPatch<String>,
    #[serde(default)]
    pub album_artist: FieldPatch<String>,
    #[serde(default)]
    pub year: FieldPatch<u32>,
    #[serde(default)]
    pub track_number: FieldPatch<u32>,
    #[serde(default)]
    pub track_total: FieldPatch<u32>,
    #[serde(default)]
    pub disc_number: FieldPatch<u32>,
    #[serde(default)]
    pub disc_total: FieldPatch<u32>,
    #[serde(default)]
    pub genre: FieldPatch<String>,
    #[serde(default)]
    pub composer: FieldPatch<String>,
    #[serde(default)]
    pub comment: FieldPatch<String>,
    #[serde(default)]
    pub bpm: FieldPatch<u32>,
    #[serde(default)]
    pub lyrics: FieldPatch<String>,
    #[serde(default)]
    pub copyright: FieldPatch<String>,
    #[serde(default)]
    pub encoded_by: FieldPatch<String>,
    #[serde(default)]
    pub custom_tags: FieldPatch<Vec<CustomMetadataTag>>,
    #[serde(default)]
    pub cover: CoverPatch,
    #[serde(default)]
    pub text_transform: TagTextTransform,
}

/// Sequential track auto-numbering options for album bulk editing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoNumberOptions {
    #[serde(default = "default_start_at")]
    pub start_at: u32,
    #[serde(default = "default_true")]
    pub set_total: bool,
    #[serde(default)]
    pub disc_number: Option<u32>,
    #[serde(default)]
    pub disc_total: Option<u32>,
}

fn default_start_at() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

impl Default for AutoNumberOptions {
    fn default() -> Self {
        Self {
            start_at: 1,
            set_total: true,
            disc_number: None,
            disc_total: None,
        }
    }
}

/// Result summary for batch tag mutations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTagWriteResult {
    pub updated: usize,
    pub failed: Vec<(String, String)>,
}

/// Per-file preview entry when parsing tags from filenames.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagFromFilenamePreview {
    pub path: String,
    pub file_name: String,
    pub matched: bool,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub genre: Option<String>,
}

/// Per-file preview entry when renaming files from embedded tags.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameFromTagsPreview {
    pub old_path: String,
    pub old_name: String,
    pub new_path: String,
    pub new_name: String,
    pub changed: bool,
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn make_cover_preview_data_url(data: &[u8]) -> Option<String> {
    let img = image::load_from_memory(data).ok()?;
    let thumb = img.thumbnail(192, 192).to_rgb8();
    let mut out = Vec::new();
    let encoder = jpeg_encoder::Encoder::new(&mut out, 82);
    encoder
        .encode(
            thumb.as_raw(),
            thumb.width() as u16,
            thumb.height() as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .ok()?;
    Some(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&out)
    ))
}

fn load_cover_picture(cover_path: &Path) -> Result<Picture> {
    let raw = std::fs::read(cover_path)?;
    let ext = cover_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (bytes, mime) = match ext.as_str() {
        "jpg" | "jpeg" => (raw, MimeType::Jpeg),
        "png" => (raw, MimeType::Png),
        _ => {
            // Convert WebP/AVIF/BMP/etc. to universally supported JPEG for audio players
            let img = image::load_from_memory(&raw)
                .map_err(|e| WandelError::ImageDecode(format!("Cover decode failed: {}", e)))?;
            let rgb = img.thumbnail(1400, 1400).to_rgb8();
            let mut jpeg_buf = Vec::new();
            let encoder = jpeg_encoder::Encoder::new(&mut jpeg_buf, 88);
            encoder
                .encode(
                    rgb.as_raw(),
                    rgb.width() as u16,
                    rgb.height() as u16,
                    jpeg_encoder::ColorType::Rgb,
                )
                .map_err(|e| WandelError::ImageEncode(format!("Cover encode failed: {}", e)))?;
            (jpeg_buf, MimeType::Jpeg)
        }
    };
    Ok(Picture::new_unchecked(
        PictureType::CoverFront,
        Some(mime),
        None,
        bytes,
    ))
}

/// Reads all standard + extended metadata tags, cover preview, and technical audio properties.
pub fn read_audio_tags(path: &Path) -> Result<AudioTagInfo> {
    let tagged_file = Probe::open(path)
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to open audio file: {}", e)))?
        .guess_file_type()
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to detect audio format: {}", e)))?
        .read()
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to read audio tags: {}", e)))?;

    let props = tagged_file.properties();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let format = format!("{:?}", tagged_file.file_type());
    let tag_types: Vec<String> = tagged_file
        .tags()
        .iter()
        .map(|t| format!("{:?}", t.tag_type()))
        .collect();

    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());

    let (
        title,
        artist,
        album,
        album_artist,
        year,
        track_number,
        track_total,
        disc_number,
        disc_total,
        genre,
        composer,
        comment,
        bpm,
        lyrics,
        copyright,
        encoded_by,
        custom_tags,
        has_cover,
        cover_mime,
        cover_bytes,
        cover_data_url,
    ) = if let Some(t) = tag {
        let pic = t.pictures().first();
        let (has_cov, cov_mime, cov_len, cov_url) = if let Some(p) = pic {
            (
                true,
                p.mime_type().map(|m| m.as_str().to_string()),
                p.data().len(),
                make_cover_preview_data_url(p.data()),
            )
        } else {
            (false, None, 0, None)
        };
        let mut custom_list: Vec<CustomMetadataTag> = Vec::new();
        for item in t.items() {
            if let ItemKey::Unknown(k) = item.key() {
                if let Some(val) = item.value().text() {
                    let kk = k.trim();
                    let vv = val.trim();
                    if !kk.is_empty() && !vv.is_empty() {
                        custom_list.push(CustomMetadataTag {
                            key: kk.to_string(),
                            value: vv.to_string(),
                        });
                    }
                }
            }
        }
        custom_list.sort_by(|a, b| a.key.cmp(&b.key));
        (
            non_empty(t.title().as_deref()),
            non_empty(t.artist().as_deref()),
            non_empty(t.album().as_deref()),
            non_empty(t.get_string(&ItemKey::AlbumArtist)),
            t.year(),
            t.track(),
            t.track_total(),
            t.disk(),
            t.disk_total(),
            non_empty(t.genre().as_deref()),
            non_empty(t.get_string(&ItemKey::Composer)),
            non_empty(t.comment().as_deref()),
            t.get_string(&ItemKey::IntegerBpm)
                .or_else(|| t.get_string(&ItemKey::Bpm))
                .and_then(|s| s.trim().parse::<u32>().ok()),
            non_empty(t.get_string(&ItemKey::Lyrics)),
            non_empty(t.get_string(&ItemKey::CopyrightMessage)),
            non_empty(t.get_string(&ItemKey::EncodedBy)),
            custom_list,
            has_cov,
            cov_mime,
            cov_len,
            cov_url,
        )
    } else {
        (
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            false,
            None,
            0,
            None,
        )
    };

    Ok(AudioTagInfo {
        path: path.to_string_lossy().into_owned(),
        file_name,
        format,
        tag_types,
        duration_secs: props.duration().as_secs_f64(),
        bitrate_kbps: props.audio_bitrate(),
        sample_rate_hz: props.sample_rate(),
        channels: props.channels(),
        title,
        artist,
        album,
        album_artist,
        year,
        track_number,
        track_total,
        disc_number,
        disc_total,
        genre,
        composer,
        comment,
        bpm,
        lyrics,
        copyright,
        encoded_by,
        custom_tags,
        has_cover,
        cover_mime,
        cover_bytes,
        cover_data_url,
    })
}

/// Reads metadata for multiple audio files in parallel via `rayon`.
pub fn read_audio_tags_batch(paths: &[PathBuf]) -> Vec<AudioTagInfo> {
    paths
        .par_iter()
        .filter_map(|p| read_audio_tags(p).ok())
        .collect()
}

fn transform_text(val: &str, mode: TagTextTransform) -> String {
    match mode {
        TagTextTransform::None => val.to_string(),
        TagTextTransform::Trim => val.trim().to_string(),
        TagTextTransform::Uppercase => val.to_uppercase(),
        TagTextTransform::Lowercase => val.to_lowercase(),
        TagTextTransform::UnderscoresToSpaces => val.replace('_', " ").trim().to_string(),
        TagTextTransform::TitleCase => val
            .split_whitespace()
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        let up: String = first.to_uppercase().collect();
                        let rest: String = chars.as_str().to_lowercase();
                        format!("{up}{rest}")
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn apply_text_transform_to_tag(tag: &mut Tag, mode: TagTextTransform) {
    if mode == TagTextTransform::None {
        return;
    }
    if let Some(v) = tag.title().map(|s| transform_text(&s, mode)) {
        tag.set_title(v);
    }
    if let Some(v) = tag.artist().map(|s| transform_text(&s, mode)) {
        tag.set_artist(v);
    }
    if let Some(v) = tag.album().map(|s| transform_text(&s, mode)) {
        tag.set_album(v);
    }
    if let Some(v) = tag
        .get_string(&ItemKey::AlbumArtist)
        .map(|s| transform_text(s, mode))
    {
        tag.insert_text(ItemKey::AlbumArtist, v);
    }
    if let Some(v) = tag.genre().map(|s| transform_text(&s, mode)) {
        tag.set_genre(v);
    }
    if let Some(v) = tag
        .get_string(&ItemKey::Composer)
        .map(|s| transform_text(s, mode))
    {
        tag.insert_text(ItemKey::Composer, v);
    }
}

struct AutoTrackSlot {
    track: u32,
    track_total: Option<u32>,
    disc: Option<u32>,
    disc_total: Option<u32>,
}

fn apply_patch_to_single_file(
    path: &Path,
    patch: &AudioTagPatch,
    cover_pic: Option<&Picture>,
    auto_track: Option<AutoTrackSlot>,
) -> Result<()> {
    let mut tagged_file = Probe::open(path)
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to open audio file: {}", e)))?
        .guess_file_type()
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to detect audio format: {}", e)))?
        .read()
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to read audio tags: {}", e)))?;

    let tag = if tagged_file.primary_tag().is_some() {
        tagged_file.primary_tag_mut().unwrap()
    } else if tagged_file.first_tag().is_some() {
        tagged_file.first_tag_mut().unwrap()
    } else {
        let tag_type = tagged_file.primary_tag_type();
        tagged_file.insert_tag(Tag::new(tag_type));
        tagged_file.primary_tag_mut().unwrap()
    };

    match &patch.title {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_title(v.clone()),
        FieldPatch::Clear => tag.remove_title(),
    }
    match &patch.artist {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_artist(v.clone()),
        FieldPatch::Clear => tag.remove_artist(),
    }
    match &patch.album {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_album(v.clone()),
        FieldPatch::Clear => tag.remove_album(),
    }
    match &patch.album_artist {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            tag.insert_text(ItemKey::AlbumArtist, v.clone());
        }
        FieldPatch::Clear => tag.remove_key(&ItemKey::AlbumArtist),
    }
    match &patch.year {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_year(*v),
        FieldPatch::Clear => tag.remove_year(),
    }
    match &patch.track_number {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_track(*v),
        FieldPatch::Clear => tag.remove_track(),
    }
    match &patch.track_total {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_track_total(*v),
        FieldPatch::Clear => tag.remove_track_total(),
    }
    match &patch.disc_number {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_disk(*v),
        FieldPatch::Clear => tag.remove_disk(),
    }
    match &patch.disc_total {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_disk_total(*v),
        FieldPatch::Clear => tag.remove_disk_total(),
    }
    match &patch.genre {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_genre(v.clone()),
        FieldPatch::Clear => tag.remove_genre(),
    }
    match &patch.composer {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            tag.insert_text(ItemKey::Composer, v.clone());
        }
        FieldPatch::Clear => tag.remove_key(&ItemKey::Composer),
    }
    match &patch.comment {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => tag.set_comment(v.clone()),
        FieldPatch::Clear => tag.remove_comment(),
    }
    match &patch.bpm {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            tag.insert_text(ItemKey::IntegerBpm, v.to_string());
            tag.insert_text(ItemKey::Bpm, v.to_string());
        }
        FieldPatch::Clear => {
            tag.remove_key(&ItemKey::IntegerBpm);
            tag.remove_key(&ItemKey::Bpm);
        }
    }
    match &patch.lyrics {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            tag.insert_text(ItemKey::Lyrics, v.clone());
        }
        FieldPatch::Clear => tag.remove_key(&ItemKey::Lyrics),
    }
    match &patch.copyright {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            tag.insert_text(ItemKey::CopyrightMessage, v.clone());
        }
        FieldPatch::Clear => tag.remove_key(&ItemKey::CopyrightMessage),
    }
    match &patch.encoded_by {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            tag.insert_text(ItemKey::EncodedBy, v.clone());
        }
        FieldPatch::Clear => tag.remove_key(&ItemKey::EncodedBy),
    }
    match &patch.custom_tags {
        FieldPatch::Keep => {}
        FieldPatch::Clear => {
            let unknown_keys: Vec<ItemKey> = tag
                .items()
                .filter(|it| matches!(it.key(), ItemKey::Unknown(_)))
                .map(|it| it.key().clone())
                .collect();
            for k in unknown_keys {
                tag.remove_key(&k);
            }
        }
        FieldPatch::Set(list) => {
            let unknown_keys: Vec<ItemKey> = tag
                .items()
                .filter(|it| matches!(it.key(), ItemKey::Unknown(_)))
                .map(|it| it.key().clone())
                .collect();
            for k in unknown_keys {
                tag.remove_key(&k);
            }
            for ct in list {
                let k = ct.key.trim();
                let v = ct.value.trim();
                if !k.is_empty() && !v.is_empty() {
                    tag.push_unchecked(lofty::tag::TagItem::new(
                        ItemKey::Unknown(k.to_string()),
                        lofty::tag::ItemValue::Text(v.to_string()),
                    ));
                }
            }
        }
    }

    if let Some(slot) = auto_track {
        tag.set_track(slot.track);
        if let Some(tt) = slot.track_total {
            tag.set_track_total(tt);
        }
        if let Some(d) = slot.disc {
            tag.set_disk(d);
        }
        if let Some(dt) = slot.disc_total {
            tag.set_disk_total(dt);
        }
    }

    apply_text_transform_to_tag(tag, patch.text_transform);

    match &patch.cover {
        CoverPatch::Keep => {}
        CoverPatch::Clear => {
            while !tag.pictures().is_empty() {
                tag.remove_picture(0);
            }
        }
        CoverPatch::SetPath(_) => {
            if let Some(pic) = cover_pic {
                while !tag.pictures().is_empty() {
                    tag.remove_picture(0);
                }
                tag.push_picture(pic.clone());
            }
        }
    }

    tagged_file
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to save audio tags: {}", e)))?;
    Ok(())
}

/// Applies a tri-state `AudioTagPatch` (and optional sequential Auto-Numbering) across 1 or N
/// audio files in parallel via `rayon` with zero re-encoding.
pub fn write_audio_tags_batch(
    paths: &[PathBuf],
    patch: &AudioTagPatch,
    auto_number: Option<&AutoNumberOptions>,
) -> BatchTagWriteResult {
    let cover_pic: Option<Picture> = match &patch.cover {
        CoverPatch::SetPath(p) => match load_cover_picture(p) {
            Ok(pic) => Some(pic),
            Err(e) => {
                return BatchTagWriteResult {
                    updated: 0,
                    failed: vec![(p.to_string_lossy().into_owned(), e.to_string())],
                };
            }
        },
        _ => None,
    };

    let total_tracks = paths.len() as u32;
    let results: Vec<(String, Result<()>)> = paths
        .par_iter()
        .enumerate()
        .map(|(idx, p)| {
            let auto_track = auto_number.map(|an| {
                let trk = an.start_at.saturating_add(idx as u32);
                let tot = if an.set_total {
                    Some(an.start_at.saturating_add(total_tracks).saturating_sub(1))
                } else {
                    None
                };
                AutoTrackSlot {
                    track: trk,
                    track_total: tot,
                    disc: an.disc_number,
                    disc_total: an.disc_total,
                }
            });
            (
                p.to_string_lossy().into_owned(),
                apply_patch_to_single_file(p, patch, cover_pic.as_ref(), auto_track),
            )
        })
        .collect();

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in results {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e.to_string())),
        }
    }
    BatchTagWriteResult { updated, failed }
}

/// Extracts the embedded front cover artwork from an audio file to `output`.
pub fn extract_audio_cover(input: &Path, output: &Path) -> Result<u64> {
    let tagged_file = Probe::open(input)
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to open audio file: {}", e)))?
        .guess_file_type()
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to detect audio format: {}", e)))?
        .read()
        .map_err(|e| WandelError::FfmpegFailed(format!("Failed to read audio tags: {}", e)))?;

    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
        .ok_or_else(|| WandelError::FfmpegFailed("Audio file has no metadata tags".into()))?;
    let pic = tag
        .pictures()
        .first()
        .ok_or_else(|| WandelError::FfmpegFailed("Audio file has no embedded cover art".into()))?;

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, pic.data())?;
    Ok(pic.data().len() as u64)
}

/// Strips all metadata tags and cover art from 1 or N audio files in parallel.
pub fn strip_audio_tags_batch(paths: &[PathBuf]) -> BatchTagWriteResult {
    let results: Vec<(String, Result<()>)> = paths
        .par_iter()
        .map(|p| {
            let res = (|| -> Result<()> {
                let tagged_file = Probe::open(p)
                    .map_err(|e| WandelError::FfmpegFailed(e.to_string()))?
                    .guess_file_type()
                    .map_err(|e| WandelError::FfmpegFailed(e.to_string()))?
                    .read()
                    .map_err(|e| WandelError::FfmpegFailed(e.to_string()))?;
                let types: Vec<_> = tagged_file.tags().iter().map(|t| t.tag_type()).collect();
                for tt in types {
                    tt.remove_from_path(p)
                        .map_err(|e| WandelError::FfmpegFailed(e.to_string()))?;
                }
                Ok(())
            })();
            (p.to_string_lossy().into_owned(), res)
        })
        .collect();

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in results {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e.to_string())),
        }
    }
    BatchTagWriteResult { updated, failed }
}

/// Parses a Kid3-style pattern like `"{track} - {artist} - {title}"` into alternating
/// `(placeholder_name, literal_separator)` segments and extracts matching fields from `stem`.
fn parse_stem_with_pattern(stem: &str, pattern: &str) -> Option<Vec<(String, String)>> {
    let mut tokens: Vec<(Option<String>, String)> = Vec::new();
    let mut chars = pattern.chars().peekable();
    let mut lit = String::new();

    while let Some(c) = chars.next() {
        if c == '{' {
            if !lit.is_empty() {
                tokens.push((None, std::mem::take(&mut lit)));
            }
            let mut key = String::new();
            for kc in chars.by_ref() {
                if kc == '}' {
                    break;
                }
                key.push(kc);
            }
            let clean_key = key.split(':').next().unwrap_or("").trim().to_lowercase();
            if !clean_key.is_empty() {
                tokens.push((Some(clean_key), String::new()));
            }
        } else {
            lit.push(c);
        }
    }
    if !lit.is_empty() {
        tokens.push((None, lit));
    }

    let mut cursor = stem;
    let mut out: Vec<(String, String)> = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        match &tokens[i] {
            (None, sep) => {
                cursor = cursor.strip_prefix(sep.as_str())?;
            }
            (Some(key), _) => {
                if let Some((None, next_sep)) = tokens.get(i + 1) {
                    let pos = cursor.find(next_sep.as_str())?;
                    let captured = cursor[..pos].trim().to_string();
                    cursor = &cursor[pos + next_sep.len()..];
                    out.push((key.clone(), captured));
                    i += 1; // consumed next_sep
                } else {
                    let captured = cursor.trim().to_string();
                    cursor = "";
                    out.push((key.clone(), captured));
                }
            }
        }
        i += 1;
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Dry-run preview of Kid3-style Tag-from-Filename parsing across 1 or N files.
pub fn preview_tags_from_filenames(
    paths: &[PathBuf],
    pattern: &str,
) -> Result<Vec<TagFromFilenamePreview>> {
    let pat = pattern.trim();
    if pat.is_empty() {
        return Err(WandelError::FfmpegFailed(
            "Filename pattern cannot be empty".into(),
        ));
    }
    let has_slash = pat.contains('/');
    let mut previews = Vec::with_capacity(paths.len());

    for p in paths {
        let file_name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let target = if has_slash {
            let parent_name = p
                .parent()
                .and_then(|pp| pp.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("");
            format!("{parent_name}/{stem}")
        } else {
            stem
        };

        let mut prev = TagFromFilenamePreview {
            path: p.to_string_lossy().into_owned(),
            file_name,
            matched: false,
            title: None,
            artist: None,
            album: None,
            year: None,
            track_number: None,
            disc_number: None,
            genre: None,
        };

        if let Some(pairs) = parse_stem_with_pattern(&target, pat) {
            prev.matched = true;
            for (k, v) in pairs {
                if v.is_empty() {
                    continue;
                }
                match k.as_str() {
                    "title" => prev.title = Some(v),
                    "artist" => prev.artist = Some(v),
                    "album" => prev.album = Some(v),
                    "genre" => prev.genre = Some(v),
                    "year" => prev.year = v.parse::<u32>().ok(),
                    "track" => prev.track_number = v.parse::<u32>().ok(),
                    "disc" => prev.disc_number = v.parse::<u32>().ok(),
                    _ => {}
                }
            }
        }
        previews.push(prev);
    }

    Ok(previews)
}

/// Parses filenames with `pattern` and writes extracted tags into all matching files in parallel.
pub fn apply_tags_from_filenames(paths: &[PathBuf], pattern: &str) -> Result<BatchTagWriteResult> {
    let previews = preview_tags_from_filenames(paths, pattern)?;
    let results: Vec<(String, Result<()>)> = previews
        .into_par_iter()
        .filter(|p| p.matched)
        .map(|prev| {
            let mut patch = AudioTagPatch::default();
            if let Some(v) = prev.title {
                patch.title = FieldPatch::Set(v);
            }
            if let Some(v) = prev.artist {
                patch.artist = FieldPatch::Set(v);
            }
            if let Some(v) = prev.album {
                patch.album = FieldPatch::Set(v);
            }
            if let Some(v) = prev.genre {
                patch.genre = FieldPatch::Set(v);
            }
            if let Some(v) = prev.year {
                patch.year = FieldPatch::Set(v);
            }
            if let Some(v) = prev.track_number {
                patch.track_number = FieldPatch::Set(v);
            }
            if let Some(v) = prev.disc_number {
                patch.disc_number = FieldPatch::Set(v);
            }
            let res = apply_patch_to_single_file(Path::new(&prev.path), &patch, None, None);
            (prev.path, res)
        })
        .collect();

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in results {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e.to_string())),
        }
    }
    Ok(BatchTagWriteResult { updated, failed })
}

fn sanitize_filename_component(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            other => other,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn render_filename_from_tags(info: &AudioTagInfo, pattern: &str) -> String {
    let track_num = info.track_number.unwrap_or(0);
    let disc_num = info.disc_number.unwrap_or(0);
    let rendered = pattern
        .replace("{track:02}", &format!("{:02}", track_num))
        .replace("{track:03}", &format!("{:03}", track_num))
        .replace("{track}", &track_num.to_string())
        .replace("{disc:02}", &format!("{:02}", disc_num))
        .replace("{disc}", &disc_num.to_string())
        .replace("{title}", info.title.as_deref().unwrap_or("Untitled"))
        .replace(
            "{artist}",
            info.artist.as_deref().unwrap_or("Unknown Artist"),
        )
        .replace("{album}", info.album.as_deref().unwrap_or("Unknown Album"))
        .replace(
            "{album_artist}",
            info.album_artist
                .as_deref()
                .or(info.artist.as_deref())
                .unwrap_or("Unknown Artist"),
        )
        .replace(
            "{year}",
            &info.year.map(|y| y.to_string()).unwrap_or_default(),
        )
        .replace("{genre}", info.genre.as_deref().unwrap_or(""));
    sanitize_filename_component(&rendered)
}

/// Dry-run preview of Kid3-style Rename-from-Tags across 1 or N files (with collision avoidance).
pub fn preview_rename_from_tags(
    paths: &[PathBuf],
    pattern: &str,
) -> Result<Vec<RenameFromTagsPreview>> {
    let pat = pattern.trim();
    if pat.is_empty() {
        return Err(WandelError::FfmpegFailed(
            "Rename pattern cannot be empty".into(),
        ));
    }
    let infos: Vec<(PathBuf, AudioTagInfo)> = paths
        .par_iter()
        .filter_map(|p| read_audio_tags(p).ok().map(|info| (p.clone(), info)))
        .collect();

    let mut used: HashSet<PathBuf> = HashSet::new();
    let mut previews = Vec::with_capacity(infos.len());

    for (p, info) in infos {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        let mut stem = render_filename_from_tags(&info, pat);
        if stem.is_empty() {
            stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("track")
                .to_string();
        }
        let parent = p.parent().unwrap_or_else(|| Path::new("."));
        let mut candidate_name = if ext.is_empty() {
            stem.clone()
        } else {
            format!("{stem}.{ext}")
        };
        let mut candidate_path = parent.join(&candidate_name);
        let mut suffix = 2u32;
        while used.contains(&candidate_path) || (candidate_path != p && candidate_path.exists()) {
            candidate_name = if ext.is_empty() {
                format!("{stem}_{suffix}")
            } else {
                format!("{stem}_{suffix}.{ext}")
            };
            candidate_path = parent.join(&candidate_name);
            suffix += 1;
        }
        used.insert(candidate_path.clone());
        let changed = candidate_path != p;
        previews.push(RenameFromTagsPreview {
            old_path: p.to_string_lossy().into_owned(),
            old_name: info.file_name,
            new_path: candidate_path.to_string_lossy().into_owned(),
            new_name: candidate_name,
            changed,
        });
    }

    Ok(previews)
}

/// Renames audio files on disk according to their embedded tags and returns `(old_path, new_path)` pairs.
pub fn apply_rename_from_tags(paths: &[PathBuf], pattern: &str) -> Result<Vec<(PathBuf, PathBuf)>> {
    let previews = preview_rename_from_tags(paths, pattern)?;
    let mut renamed = Vec::new();
    for prev in previews {
        if !prev.changed {
            continue;
        }
        let old_p = PathBuf::from(&prev.old_path);
        let new_p = PathBuf::from(&prev.new_path);
        std::fs::rename(&old_p, &new_p)?;
        renamed.push((old_p, new_p));
    }
    Ok(renamed)
}

fn csv_escape_field(val: &str) -> String {
    if val.contains(',') || val.contains('"') || val.contains('\n') || val.contains('\r') {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_string()
    }
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

/// Exports metadata tags of 1 or N audio files to an RFC-4180 CSV spreadsheet for bulk editing
/// in Excel, Numbers, or Google Sheets.
pub fn export_audio_tags_csv(paths: &[PathBuf], output_csv: &Path) -> Result<(usize, u64)> {
    let infos = read_audio_tags_batch(paths);
    let mut out = String::from(
        "path,file_name,title,artist,album,album_artist,year,track_number,track_total,disc_number,disc_total,genre,composer,bpm,comment\n",
    );
    for info in &infos {
        let row = [
            info.path.as_str(),
            info.file_name.as_str(),
            info.title.as_deref().unwrap_or(""),
            info.artist.as_deref().unwrap_or(""),
            info.album.as_deref().unwrap_or(""),
            info.album_artist.as_deref().unwrap_or(""),
            &info.year.map(|v| v.to_string()).unwrap_or_default(),
            &info.track_number.map(|v| v.to_string()).unwrap_or_default(),
            &info.track_total.map(|v| v.to_string()).unwrap_or_default(),
            &info.disc_number.map(|v| v.to_string()).unwrap_or_default(),
            &info.disc_total.map(|v| v.to_string()).unwrap_or_default(),
            info.genre.as_deref().unwrap_or(""),
            info.composer.as_deref().unwrap_or(""),
            &info.bpm.map(|v| v.to_string()).unwrap_or_default(),
            info.comment.as_deref().unwrap_or(""),
        ];
        let escaped: Vec<String> = row.iter().map(|f| csv_escape_field(f)).collect();
        out.push_str(&escaped.join(","));
        out.push('\n');
    }
    if let Some(parent) = output_csv.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output_csv, out.as_bytes())?;
    Ok((infos.len(), out.len() as u64))
}

/// Imports an edited CSV spreadsheet (matching `export_audio_tags_csv` headers) and losslessly
/// updates all listed audio files in parallel via `rayon` + `lofty`.
pub fn import_audio_tags_csv(csv_path: &Path) -> Result<BatchTagWriteResult> {
    let raw = std::fs::read_to_string(csv_path)?;
    let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Ok(BatchTagWriteResult {
            updated: 0,
            failed: Vec::new(),
        });
    };
    let headers: Vec<String> = parse_csv_line(header_line)
        .into_iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let Some(path_idx) = col("path") else {
        return Err(WandelError::FfmpegFailed(
            "CSV must include a 'path' column".into(),
        ));
    };

    let rows: Vec<Vec<String>> = lines.map(parse_csv_line).collect();
    let results: Vec<(String, Result<()>)> = rows
        .into_par_iter()
        .filter_map(|cols| {
            let p_str = cols.get(path_idx)?.trim().to_string();
            if p_str.is_empty() {
                return None;
            }
            let get_str = |name: &str| -> FieldPatch<String> {
                col(name)
                    .and_then(|i| cols.get(i))
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map_or(FieldPatch::Keep, |s| FieldPatch::Set(s.to_string()))
            };
            let get_u32 = |name: &str| -> FieldPatch<u32> {
                col(name)
                    .and_then(|i| cols.get(i))
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .map_or(FieldPatch::Keep, FieldPatch::Set)
            };
            let patch = AudioTagPatch {
                title: get_str("title"),
                artist: get_str("artist"),
                album: get_str("album"),
                album_artist: get_str("album_artist"),
                year: get_u32("year"),
                track_number: get_u32("track_number"),
                track_total: get_u32("track_total"),
                disc_number: get_u32("disc_number"),
                disc_total: get_u32("disc_total"),
                genre: get_str("genre"),
                composer: get_str("composer"),
                bpm: get_u32("bpm"),
                comment: get_str("comment"),
                ..Default::default()
            };
            let res = apply_patch_to_single_file(Path::new(&p_str), &patch, None, None);
            Some((p_str, res))
        })
        .collect();

    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in results {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e.to_string())),
        }
    }
    Ok(BatchTagWriteResult { updated, failed })
}
