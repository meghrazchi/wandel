//! High-performance multi-track video editor & vast transition engine.
//!
//! Supports combining multiple video clips, photos (with Ken Burns motion), and title cards,
//! per-clip trim/split/crop/speed/color/volume, 46 native FFmpeg `xfade` transitions
//! (with a featured Top 10 World-Class shelf), independent extracted/music audio tracks with
//! independent trimming & fades, timed text overlays, GPU hardware encoding, and live progress.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::{Result, WandelError};
use crate::image_engine::{render_styled_overlay_png, render_title_card_png};
use crate::settings::{MediaBrandingSettings, NormalizedCrop, VideoColorFilter};
use crate::video_engine::HardwareCapabilities;

/// Motion preset applied to still photo clips on the timeline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KenBurnsPreset {
    #[default]
    None,
    ZoomIn,
    ZoomOut,
    PanLeft,
    PanRight,
}

/// Kind of item on the main video track (V1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    #[default]
    Video,
    Image,
    TitleCard,
}

/// Output codec for timeline export.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportCodec {
    #[default]
    H264,
    H265,
}

/// Export speed vs quality tier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportQuality {
    FastGpu,
    #[default]
    High,
    Master,
}

/// Metadata descriptor for each transition in the catalog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub top10: bool,
    pub description: &'static str,
}

/// Returns the complete catalog of 46 native FFmpeg `xfade` transitions, including the Top 10 featured shelf.
pub fn list_video_transitions() -> Vec<TransitionInfo> {
    vec![
        // Top 10 World-Class Featured Transitions
        TransitionInfo {
            id: "dissolve",
            label: "Cross Dissolve",
            category: "Fades & Dissolves",
            top10: true,
            description: "Smooth cinema blend between scenes",
        },
        TransitionInfo {
            id: "fadeblack",
            label: "Dip to Black",
            category: "Fades & Dissolves",
            top10: true,
            description: "Classic theatrical fade through black",
        },
        TransitionInfo {
            id: "fadewhite",
            label: "Dip to White",
            category: "Fades & Dissolves",
            top10: true,
            description: "Dreamy flash-cut fade through white",
        },
        TransitionInfo {
            id: "smoothleft",
            label: "Smooth Push Left",
            category: "Slides & Smooth",
            top10: true,
            description: "Silky momentum slide to the left",
        },
        TransitionInfo {
            id: "smoothright",
            label: "Smooth Push Right",
            category: "Slides & Smooth",
            top10: true,
            description: "Silky momentum slide to the right",
        },
        TransitionInfo {
            id: "zoomin",
            label: "Cinema Zoom In",
            category: "Creative & Cinema",
            top10: true,
            description: "Dynamic punch-in zoom transition",
        },
        TransitionInfo {
            id: "hblur",
            label: "Blur Dissolve",
            category: "Fades & Dissolves",
            top10: true,
            description: "Optical focus-pull whip blur blend",
        },
        TransitionInfo {
            id: "circleopen",
            label: "Iris Circle Open",
            category: "Geometric & Iris",
            top10: true,
            description: "Classic cinema iris circular reveal",
        },
        TransitionInfo {
            id: "radial",
            label: "Radial Clock Wipe",
            category: "Geometric & Iris",
            top10: true,
            description: "Sweeping 360-degree clock wipe",
        },
        TransitionInfo {
            id: "diagtl",
            label: "Diagonal Slash",
            category: "Wipes",
            top10: true,
            description: "Energetic top-left diagonal wipe",
        },
        // Additional Fades & Dissolves
        TransitionInfo {
            id: "fade",
            label: "Linear Fade",
            category: "Fades & Dissolves",
            top10: false,
            description: "Clean linear alpha crossfade",
        },
        TransitionInfo {
            id: "fadegrays",
            label: "Fade Grayscale",
            category: "Fades & Dissolves",
            top10: false,
            description: "Desaturate through monochrome gray",
        },
        TransitionInfo {
            id: "distance",
            label: "Distance Morph",
            category: "Fades & Dissolves",
            top10: false,
            description: "Color-distance blend transition",
        },
        // Additional Wipes
        TransitionInfo {
            id: "wipeleft",
            label: "Wipe Left",
            category: "Wipes",
            top10: false,
            description: "Clean horizontal wipe left",
        },
        TransitionInfo {
            id: "wiperight",
            label: "Wipe Right",
            category: "Wipes",
            top10: false,
            description: "Clean horizontal wipe right",
        },
        TransitionInfo {
            id: "wipeup",
            label: "Wipe Up",
            category: "Wipes",
            top10: false,
            description: "Clean vertical wipe upward",
        },
        TransitionInfo {
            id: "wipedown",
            label: "Wipe Down",
            category: "Wipes",
            top10: false,
            description: "Clean vertical wipe downward",
        },
        TransitionInfo {
            id: "wipetl",
            label: "Corner Wipe TL",
            category: "Wipes",
            top10: false,
            description: "Corner wipe from top-left",
        },
        TransitionInfo {
            id: "wipetr",
            label: "Corner Wipe TR",
            category: "Wipes",
            top10: false,
            description: "Corner wipe from top-right",
        },
        TransitionInfo {
            id: "wipebl",
            label: "Corner Wipe BL",
            category: "Wipes",
            top10: false,
            description: "Corner wipe from bottom-left",
        },
        TransitionInfo {
            id: "wipebr",
            label: "Corner Wipe BR",
            category: "Wipes",
            top10: false,
            description: "Corner wipe from bottom-right",
        },
        TransitionInfo {
            id: "diagtr",
            label: "Diagonal Slash TR",
            category: "Wipes",
            top10: false,
            description: "Diagonal wipe from top-right",
        },
        TransitionInfo {
            id: "diagbl",
            label: "Diagonal Slash BL",
            category: "Wipes",
            top10: false,
            description: "Diagonal wipe from bottom-left",
        },
        TransitionInfo {
            id: "diagbr",
            label: "Diagonal Slash BR",
            category: "Wipes",
            top10: false,
            description: "Diagonal wipe from bottom-right",
        },
        // Additional Slides & Smooth Moves
        TransitionInfo {
            id: "slideleft",
            label: "Slide Left",
            category: "Slides & Smooth",
            top10: false,
            description: "Hard push slide left",
        },
        TransitionInfo {
            id: "slideright",
            label: "Slide Right",
            category: "Slides & Smooth",
            top10: false,
            description: "Hard push slide right",
        },
        TransitionInfo {
            id: "slideup",
            label: "Slide Up",
            category: "Slides & Smooth",
            top10: false,
            description: "Hard push slide up",
        },
        TransitionInfo {
            id: "slidedown",
            label: "Slide Down",
            category: "Slides & Smooth",
            top10: false,
            description: "Hard push slide down",
        },
        TransitionInfo {
            id: "smoothup",
            label: "Smooth Push Up",
            category: "Slides & Smooth",
            top10: false,
            description: "Soft feathered slide upward",
        },
        TransitionInfo {
            id: "smoothdown",
            label: "Smooth Push Down",
            category: "Slides & Smooth",
            top10: false,
            description: "Soft feathered slide downward",
        },
        TransitionInfo {
            id: "coverleft",
            label: "Cover Left",
            category: "Slides & Smooth",
            top10: false,
            description: "Next clip slides over from right",
        },
        TransitionInfo {
            id: "coverright",
            label: "Cover Right",
            category: "Slides & Smooth",
            top10: false,
            description: "Next clip slides over from left",
        },
        TransitionInfo {
            id: "revealleft",
            label: "Reveal Left",
            category: "Slides & Smooth",
            top10: false,
            description: "Current clip slides away left",
        },
        TransitionInfo {
            id: "revealright",
            label: "Reveal Right",
            category: "Slides & Smooth",
            top10: false,
            description: "Current clip slides away right",
        },
        // Additional Geometric & Iris
        TransitionInfo {
            id: "circleclose",
            label: "Iris Circle Close",
            category: "Geometric & Iris",
            top10: false,
            description: "Closing circular iris",
        },
        TransitionInfo {
            id: "circlecrop",
            label: "Circle Crop",
            category: "Geometric & Iris",
            top10: false,
            description: "Circular crop shrink and expand",
        },
        TransitionInfo {
            id: "rectcrop",
            label: "Rectangle Crop",
            category: "Geometric & Iris",
            top10: false,
            description: "Rectangular frame crop cut",
        },
        TransitionInfo {
            id: "horzopen",
            label: "Curtain Open H",
            category: "Geometric & Iris",
            top10: false,
            description: "Horizontal barn-door open",
        },
        TransitionInfo {
            id: "horzclose",
            label: "Curtain Close H",
            category: "Geometric & Iris",
            top10: false,
            description: "Horizontal barn-door close",
        },
        TransitionInfo {
            id: "vertopen",
            label: "Curtain Open V",
            category: "Geometric & Iris",
            top10: false,
            description: "Vertical shutter open",
        },
        TransitionInfo {
            id: "vertclose",
            label: "Curtain Close V",
            category: "Geometric & Iris",
            top10: false,
            description: "Vertical shutter close",
        },
        // Additional Creative & Cinema
        TransitionInfo {
            id: "pixelize",
            label: "Pixelize Mosaic",
            category: "Creative & Cinema",
            top10: false,
            description: "Retro mosaic block dissolve",
        },
        TransitionInfo {
            id: "squeezeh",
            label: "Squeeze Horizontal",
            category: "Creative & Cinema",
            top10: false,
            description: "Elastic horizontal squeeze",
        },
        TransitionInfo {
            id: "squeezev",
            label: "Squeeze Vertical",
            category: "Creative & Cinema",
            top10: false,
            description: "Elastic vertical squeeze",
        },
        TransitionInfo {
            id: "hlslice",
            label: "Horizontal Slice L",
            category: "Creative & Cinema",
            top10: false,
            description: "Venetian blinds slice left",
        },
        TransitionInfo {
            id: "hrslice",
            label: "Horizontal Slice R",
            category: "Creative & Cinema",
            top10: false,
            description: "Venetian blinds slice right",
        },
    ]
}

fn sanitize_transition_id(id: &str) -> &'static str {
    let low = id.trim().to_ascii_lowercase();
    for t in list_video_transitions() {
        if t.id == low {
            return t.id;
        }
    }
    "dissolve"
}

/// A single clip on the main video timeline (V1).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineClip {
    pub id: String,
    #[serde(default)]
    pub kind: ClipKind,
    /// Source video or image path (unused when `kind == ClipKind::TitleCard`).
    #[serde(default)]
    pub path: String,
    /// Trim start in source media (seconds).
    #[serde(default)]
    pub in_secs: f64,
    /// Trim end in source media (seconds; 0 or <= in_secs means use full duration).
    #[serde(default)]
    pub out_secs: f64,
    /// Explicit duration for still photos or title cards (seconds, default 3.5).
    #[serde(default = "default_still_duration")]
    pub duration_secs: f64,
    /// Playback speed multiplier (`0.25..=4.0`, default `1.0`).
    #[serde(default = "default_one_f32")]
    pub speed: f32,
    /// Play video clip (and its audio) in reverse.
    #[serde(default)]
    pub reverse: bool,
    /// Clip audio volume (`0.0..=2.0`, default `1.0`).
    #[serde(default = "default_one_f32")]
    pub volume: f32,
    /// Mute clip's original audio (e.g. after extracting sound to Track A1).
    #[serde(default)]
    pub muted: bool,
    /// Optional per-clip normalized crop box (`0.0..=1.0`).
    #[serde(default)]
    pub crop: Option<NormalizedCrop>,
    #[serde(default)]
    pub rotate: u16,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default)]
    pub color_filter: VideoColorFilter,
    #[serde(default)]
    pub brightness: f32,
    #[serde(default = "default_one_f32")]
    pub contrast: f32,
    #[serde(default = "default_one_f32")]
    pub saturation: f32,
    #[serde(default)]
    pub vignette: bool,
    #[serde(default)]
    pub ken_burns: KenBurnsPreset,
    /// Optional custom Start crop box for interactive Ken Burns animation.
    #[serde(default)]
    pub ken_burns_start: Option<NormalizedCrop>,
    /// Optional custom End crop box for interactive Ken Burns animation.
    #[serde(default)]
    pub ken_burns_end: Option<NormalizedCrop>,
    /// Title card fields (used when `kind == ClipKind::TitleCard`).
    #[serde(default)]
    pub title_text: Option<String>,
    #[serde(default)]
    pub subtitle_text: Option<String>,
    #[serde(default)]
    pub bg_hex: Option<String>,
    #[serde(default)]
    pub accent_hex: Option<String>,
}

fn default_still_duration() -> f64 {
    3.5
}
fn default_one_f32() -> f32 {
    1.0
}
fn default_width() -> u32 {
    1920
}
fn default_height() -> u32 {
    1080
}
fn default_fps() -> u32 {
    30
}
fn default_true() -> bool {
    true
}

/// Transition placed between clip `i` and clip `i + 1`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineTransition {
    /// Transition id from `list_video_transitions()` (or `"none"` for a hard cut).
    pub kind: String,
    /// Overlap duration in seconds (`0.1..=3.0`, default `0.75`).
    #[serde(default = "default_trans_dur")]
    pub duration_secs: f64,
}

fn default_trans_dur() -> f64 {
    0.75
}

/// Independent audio clip on Track A1 (extracted video sound, music, or voiceover).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineAudioTrack {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub label: String,
    /// Timeline start offset in seconds.
    #[serde(default)]
    pub start_at_secs: f64,
    /// Trim start inside the audio file (seconds).
    #[serde(default)]
    pub trim_in_secs: f64,
    /// Trim end inside the audio file (0 = full duration).
    #[serde(default)]
    pub trim_out_secs: f64,
    #[serde(default = "default_one_f32")]
    pub volume: f32,
    #[serde(default)]
    pub fade_in_secs: f64,
    #[serde(default)]
    pub fade_out_secs: f64,
    /// Automatically duck this track's volume when main video track audio is active.
    #[serde(default)]
    pub duck_under_video: bool,
    /// Mute this audio strip on the timeline and during export.
    #[serde(default)]
    pub muted: bool,
    /// 5-band voice equalizer gains in dB (`80, 250, 1000, 4000, 12000` Hz, `-12..=+12`).
    #[serde(default)]
    pub eq_bands: [f32; 5],
    /// Optional explicit audio lane index (`0` = Extracted Audio A1, `1+` = Audio A2, A3...).
    #[serde(default)]
    pub lane_index: Option<usize>,
}

const VOICE_EQ_FREQS: [u32; 5] = [80, 250, 1000, 4000, 12000];

fn build_audio_track_filters(
    at: &TimelineAudioTrack,
    effective_dur: f64,
    delay_ms: u64,
) -> Vec<String> {
    let mut af: Vec<String> = vec![
        "aresample=48000".into(),
        "aformat=sample_fmts=fltp:channel_layouts=stereo".into(),
    ];
    for (freq, &gain) in VOICE_EQ_FREQS.iter().zip(at.eq_bands.iter()) {
        if gain.abs() >= 0.25 {
            af.push(format!(
                "equalizer=f={freq}:width_type=o:width=1.0:g={:.1}",
                gain.clamp(-12.0, 12.0)
            ));
        }
    }
    if (at.volume - 1.0).abs() > 0.01 {
        af.push(format!("volume={:.3}", at.volume.clamp(0.0, 2.0)));
    }
    if at.fade_in_secs > 0.05 {
        let d = at.fade_in_secs.min((effective_dur * 0.9).max(0.05));
        af.push(format!("afade=t=in:st=0:d={d:.3}"));
    }
    if at.fade_out_secs > 0.05 && effective_dur > 0.1 {
        let d = at.fade_out_secs.min((effective_dur * 0.9).max(0.05));
        let st = (effective_dur - d).max(0.0);
        af.push(format!("afade=t=out:st={st:.3}:d={d:.3}"));
    }
    if delay_ms > 0 {
        af.push(format!("adelay={delay_ms}|{delay_ms}"));
    }
    af
}

/// Timed text / title overlay on Track T1.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineOverlay {
    pub id: String,
    pub text: String,
    pub start_secs: f64,
    pub end_secs: f64,
    /// Placement preset: `"bottom"`, `"top"`, `"center"`, or `"lower_third"`.
    #[serde(default)]
    pub position: Option<String>,
    /// Base font size in px at 720p (`14..=96`, default `36`).
    #[serde(default)]
    pub font_size: Option<u32>,
    /// Text foreground color hex (default `"#ffffff"`).
    #[serde(default)]
    pub color_hex: Option<String>,
    /// Pill background color hex (default `"#0f172a"`).
    #[serde(default)]
    pub bg_hex: Option<String>,
    /// Overall opacity (`0.1..=1.0`, default `0.92`).
    #[serde(default)]
    pub opacity: Option<f32>,
}

fn default_media_overlay_kind() -> String {
    "image".into()
}
fn default_overlay_x() -> f32 {
    0.68
}
fn default_overlay_y() -> f32 {
    0.06
}
fn default_overlay_scale() -> f32 {
    28.0
}

/// Picture-in-Picture, B-Roll video, or Logo overlay on Track V2.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMediaOverlay {
    pub id: String,
    /// `"image"` or `"video"`.
    #[serde(default = "default_media_overlay_kind")]
    pub kind: String,
    pub path: String,
    pub start_secs: f64,
    pub end_secs: f64,
    /// Normalized top-left X coordinate (`0.0..=1.0`).
    #[serde(default = "default_overlay_x")]
    pub x: f32,
    /// Normalized top-left Y coordinate (`0.0..=1.0`).
    #[serde(default = "default_overlay_y")]
    pub y: f32,
    /// Overlay width as percentage of output canvas width (`10.0..=100.0`).
    #[serde(default = "default_overlay_scale")]
    pub scale_percent: f32,
    /// Overlay opacity (`0.0..=1.0`).
    #[serde(default = "default_one_f32")]
    pub opacity: f32,
    /// Mute audio from B-Roll video overlay (default `true`).
    #[serde(default = "default_true")]
    pub muted: bool,
}

/// Complete multi-track video editor project ready for rendering or saving as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineProject {
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub codec: ExportCodec,
    #[serde(default)]
    pub quality: ExportQuality,
    #[serde(default = "default_true")]
    pub use_hardware_accel: bool,
    pub clips: Vec<TimelineClip>,
    #[serde(default)]
    pub transitions: Vec<TimelineTransition>,
    #[serde(default)]
    pub audio_tracks: Vec<TimelineAudioTrack>,
    #[serde(default)]
    pub overlays: Vec<TimelineOverlay>,
    #[serde(default)]
    pub media_overlays: Vec<TimelineMediaOverlay>,
    /// Automatic Wandel name, copyright, credit & custom tags stamped on exported video.
    #[serde(default)]
    pub branding: MediaBrandingSettings,
}

/// Output summary returned after rendering a `TimelineProject`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRenderResult {
    pub output_path: String,
    pub output_bytes: u64,
    pub duration_secs: f64,
    pub used_fast_copy: bool,
    pub encoder_used: String,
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

fn probe_media_info(path: &Path, ffprobe_path: Option<&Path>) -> (f64, bool) {
    let Some(fp) = ffprobe_path else {
        return (5.0, false);
    };
    let mut cmd = Command::new(fp);
    hide_window(&mut cmd);
    let Ok(out) = cmd
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
    else {
        return (5.0, false);
    };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return (5.0, false);
    };
    let dur = val
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(5.0);
    let has_audio = val
        .get("streams")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .any(|st| st.get("codec_type").and_then(|c| c.as_str()) == Some("audio"))
        })
        .unwrap_or(false);
    (dur.max(0.1), has_audio)
}

/// Extract the audio stream from a video clip cleanly to an `.m4a` file so it can be placed
/// on Track A1 and trimmed/shifted independently from the video clip.
/// Returns `(duration_secs, output_bytes)`.
pub fn extract_clip_audio(
    video_path: &Path,
    output_audio: &Path,
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
) -> Result<(f64, u64)> {
    if let Some(parent) = output_audio.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    let out = cmd
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(video_path)
        .args(["-map", "0:a:0", "-vn", "-c:a", "aac", "-b:a", "192k"])
        .arg(output_audio)
        .output()?;
    if !out.status.success() {
        return Err(WandelError::FfmpegFailed(format!(
            "Audio extraction failed (clip may have no audio track): {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let bytes = std::fs::metadata(output_audio)?.len();
    let (dur, _) = probe_media_info(output_audio, ffprobe_path);
    Ok((dur, bytes))
}

/// Result returned by inline zero-dialog audio detachment (`detach_clip_audio_cached`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedAudioResult {
    pub path: String,
    pub duration_secs: f64,
    pub peaks: Vec<f32>,
}

/// Extracts `bins` normalized (`0.0..=1.0`) RMS amplitude waveform peaks from any audio or video
/// file using a fast single-pass 8 kHz mono `s16le` FFmpeg pipe (~40ms).
pub fn extract_audio_peaks(media_path: &Path, bins: usize, ffmpeg_path: &Path) -> Result<Vec<f32>> {
    let target_bins = bins.clamp(16, 240);
    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    let out = cmd
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(media_path)
        .args(["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1"])
        .output()?;
    if !out.status.success() || out.stdout.len() < 4 {
        return Ok(vec![0.15; target_bins]);
    }

    let samples: Vec<i16> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    if samples.is_empty() {
        return Ok(vec![0.15; target_bins]);
    }

    let chunk_len = (samples.len() / target_bins).max(1);
    let mut raw_peaks = Vec::with_capacity(target_bins);
    let mut max_val = 0.001f32;
    for i in 0..target_bins {
        let start = i * chunk_len;
        if start >= samples.len() {
            raw_peaks.push(0.0);
            continue;
        }
        let end = ((i + 1) * chunk_len).min(samples.len());
        let mut sum_sq = 0.0f64;
        for &s in &samples[start..end] {
            let v = f64::from(s) / 32768.0;
            sum_sq += v * v;
        }
        let rms = (sum_sq / (end - start) as f64).sqrt() as f32;
        if rms > max_val {
            max_val = rms;
        }
        raw_peaks.push(rms);
    }

    Ok(raw_peaks
        .into_iter()
        .map(|p| (p / max_val).clamp(0.05, 1.0))
        .collect())
}

/// Immediately detaches audio from a video clip into a managed cache file (zero save dialog)
/// and computes normalized waveform peak bars for timeline display.
pub fn detach_clip_audio_cached(
    video_path: &Path,
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
) -> Result<DetachedAudioResult> {
    let cache_dir = std::env::temp_dir().join("wandel_editor_audio_cache");
    std::fs::create_dir_all(&cache_dir)?;
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("clip");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dest = cache_dir.join(format!("{}_{}.m4a", stem, nanos));
    let (dur, _) = extract_clip_audio(video_path, &dest, ffmpeg_path, ffprobe_path)?;
    let peaks = extract_audio_peaks(&dest, 80, ffmpeg_path).unwrap_or_else(|_| vec![0.3; 80]);
    Ok(DetachedAudioResult {
        path: dest.to_string_lossy().into_owned(),
        duration_secs: dur,
        peaks,
    })
}

/// Captures a single still PNG frame from `video_path` at `time_secs` into a managed cache file
/// for instant Freeze Frame insertion on Track V1.
pub fn capture_freeze_frame_cached(
    video_path: &Path,
    time_secs: f64,
    ffmpeg_path: &Path,
) -> Result<String> {
    let cache_dir = std::env::temp_dir().join("wandel_editor_freeze_cache");
    std::fs::create_dir_all(&cache_dir)?;
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("frame");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dest = cache_dir.join(format!("{}_{}.png", stem, nanos));

    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    let out = cmd
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &format!("{:.3}", time_secs.max(0.0)),
            "-i",
        ])
        .arg(video_path)
        .args(["-frames:v", "1", "-q:v", "2"])
        .arg(&dest)
        .output()?;
    if !out.status.success() || !dest.exists() {
        return Err(WandelError::FfmpegFailed(format!(
            "Freeze frame capture failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(dest.to_string_lossy().into_owned())
}

/// Mixes/combines one or more `TimelineAudioTrack` strips (preserving their relative timeline
/// offsets, trims, volumes, fades, and 5-band voice EQ) into a single cached `.m4a` file
/// with freshly computed 80-bin waveform peaks.
pub fn combine_audio_tracks_cached(
    tracks: &[TimelineAudioTrack],
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
) -> Result<DetachedAudioResult> {
    let active: Vec<&TimelineAudioTrack> = tracks
        .iter()
        .filter(|t| !t.muted && !t.path.trim().is_empty())
        .collect();
    if active.is_empty() {
        return Err(WandelError::FfmpegFailed(
            "No active (unmuted) audio tracks to combine".into(),
        ));
    }

    let cache_dir = std::env::temp_dir().join("wandel_editor_audio_cache");
    std::fs::create_dir_all(&cache_dir)?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dest = cache_dir.join(format!("combined_audio_{nanos}.m4a"));

    let min_start = active
        .iter()
        .map(|t| t.start_at_secs.max(0.0))
        .fold(f64::INFINITY, f64::min);

    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);

    let mut durations = Vec::with_capacity(active.len());
    for at in &active {
        let (src_dur, _) = probe_media_info(Path::new(&at.path), ffprobe_path);
        let trim_in = at.trim_in_secs.clamp(0.0, (src_dur - 0.05).max(0.0));
        let eff_dur = if at.trim_out_secs > trim_in + 0.05 {
            (at.trim_out_secs.min(src_dur) - trim_in).max(0.1)
        } else {
            (src_dur - trim_in).max(0.1)
        };
        durations.push(eff_dur);
        if trim_in > 0.01 {
            cmd.args(["-ss", &format!("{trim_in:.3}")]);
        }
        if at.trim_out_secs > trim_in + 0.05 {
            cmd.args(["-t", &format!("{eff_dur:.3}")]);
        }
        cmd.arg("-i").arg(&at.path);
    }

    let mut filters = Vec::new();
    let mut labels = Vec::with_capacity(active.len());
    for (idx, (at, &eff_dur)) in active.iter().zip(durations.iter()).enumerate() {
        let rel_start = (at.start_at_secs.max(0.0) - min_start).max(0.0);
        let delay_ms = (rel_start * 1000.0).round() as u64;
        let af = build_audio_track_filters(at, eff_dur, delay_ms);
        let lbl = format!("[acmb{idx}]");
        filters.push(format!("[{idx}:a]{}{lbl}", af.join(",")));
        labels.push(lbl);
    }

    let final_lbl = if labels.len() == 1 {
        labels[0].clone()
    } else {
        filters.push(format!(
            "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[aout]",
            labels.join(""),
            labels.len()
        ));
        "[aout]".into()
    };

    let out = cmd
        .args(["-filter_complex", &filters.join(";")])
        .args(["-map", &final_lbl, "-c:a", "aac", "-b:a", "192k"])
        .arg(&dest)
        .output()?;
    if !out.status.success() || !dest.exists() {
        return Err(WandelError::FfmpegFailed(format!(
            "Combine audio failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }

    let (dur, _) = probe_media_info(&dest, ffprobe_path);
    let peaks = extract_audio_peaks(&dest, 80, ffmpeg_path).unwrap_or_else(|_| vec![0.3; 80]);
    Ok(DetachedAudioResult {
        path: dest.to_string_lossy().into_owned(),
        duration_secs: dur,
        peaks,
    })
}

/// Generate a compact horizontal filmstrip PNG data URL (`data:image/png;base64,...`) for a video clip.
pub fn generate_clip_filmstrip(
    video_path: &Path,
    frames: u32,
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
) -> Result<String> {
    use base64::Engine;
    let count = frames.clamp(2, 16);
    let (dur, _) = probe_media_info(video_path, ffprobe_path);
    let fps = (f64::from(count) / dur.max(0.5)).max(0.05);
    let vf = format!(
        "fps={fps:.4},scale=96:54:force_original_aspect_ratio=increase,crop=96:54,tile={count}x1"
    );

    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    let out = cmd
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(video_path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &vf,
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ])
        .output()?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(WandelError::FfmpegFailed(
            "Filmstrip thumbnail generation failed".into(),
        ));
    }
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&out.stdout)
    ))
}

fn pick_video_encoder(
    project: &TimelineProject,
    hw: &HardwareCapabilities,
) -> (String, Vec<String>) {
    let mut args = Vec::new();
    let enc = if project.use_hardware_accel {
        match project.codec {
            ExportCodec::H264 => hw
                .h264_hw_encoder
                .clone()
                .unwrap_or_else(|| "libx264".into()),
            ExportCodec::H265 => hw
                .h265_hw_encoder
                .clone()
                .unwrap_or_else(|| "libx265".into()),
        }
    } else {
        match project.codec {
            ExportCodec::H264 => "libx264".into(),
            ExportCodec::H265 => "libx265".into(),
        }
    };

    if enc.contains("videotoolbox") {
        let q = match project.quality {
            ExportQuality::FastGpu => "65",
            ExportQuality::High => "75",
            ExportQuality::Master => "88",
        };
        args.extend(["-q:v".into(), q.into()]);
    } else if enc.contains("nvenc") {
        let (cq, preset) = match project.quality {
            ExportQuality::FastGpu => ("23", "p4"),
            ExportQuality::High => ("18", "p6"),
            ExportQuality::Master => ("14", "p7"),
        };
        args.extend([
            "-rc".into(),
            "vbr".into(),
            "-cq".into(),
            cq.into(),
            "-preset".into(),
            preset.into(),
        ]);
    } else if enc == "libx264" || enc == "libx265" {
        let (crf, preset) = match project.quality {
            ExportQuality::FastGpu => ("22", "veryfast"),
            ExportQuality::High => ("18", "medium"),
            ExportQuality::Master => ("14", "slow"),
        };
        args.extend(["-crf".into(), crf.into(), "-preset".into(), preset.into()]);
    } else {
        let br = match project.quality {
            ExportQuality::FastGpu => "6M",
            ExportQuality::High => "12M",
            ExportQuality::Master => "24M",
        };
        args.extend(["-b:v".into(), br.into()]);
    }
    (enc, args)
}

/// Validates a `TimelineProject` before rendering and returns human-readable issues
/// (missing source files, invalid dimensions/FPS, empty timeline).
pub fn validate_timeline_project(project: &TimelineProject) -> Vec<String> {
    let mut issues = Vec::new();
    if project.clips.is_empty() {
        issues.push("Timeline has no clips on Video Line V1 to export.".into());
    }
    if project.width < 160 || project.height < 120 {
        issues.push(format!(
            "Output resolution {}x{} is too small (min 160x120).",
            project.width, project.height
        ));
    }
    if project.fps < 10 || project.fps > 120 {
        issues.push(format!(
            "Output FPS {} must be between 10 and 120.",
            project.fps
        ));
    }
    for (i, c) in project.clips.iter().enumerate() {
        if c.kind != ClipKind::TitleCard {
            let p = Path::new(&c.path);
            if c.path.trim().is_empty() || !p.exists() {
                issues.push(format!("Video clip #{} file not found: {}", i + 1, c.path));
            }
        }
        if c.kind == ClipKind::Video && c.out_secs > 0.05 && c.out_secs <= c.in_secs + 0.05 {
            issues.push(format!(
                "Video clip #{} has invalid trim range ({:.2}s .. {:.2}s).",
                i + 1,
                c.in_secs,
                c.out_secs
            ));
        }
    }
    for (i, at) in project.audio_tracks.iter().enumerate() {
        if at.muted {
            continue;
        }
        let p = Path::new(&at.path);
        if at.path.trim().is_empty() || !p.exists() {
            issues.push(format!(
                "Audio track #{} ('{}') file not found: {}",
                i + 1,
                at.label,
                at.path
            ));
        }
    }
    for (i, mo) in project.media_overlays.iter().enumerate() {
        let p = Path::new(&mo.path);
        if mo.path.trim().is_empty() || !p.exists() {
            issues.push(format!(
                "Track V2 overlay #{} file not found: {}",
                i + 1,
                mo.path
            ));
        }
    }
    issues
}

fn probe_stream_signature(
    path: &Path,
    ffprobe_path: Option<&Path>,
) -> Option<(String, u64, u64, String)> {
    let fp = ffprobe_path?;
    let mut cmd = Command::new(fp);
    hide_window(&mut cmd);
    let out = cmd
        .args(["-v", "quiet", "-print_format", "json", "-show_streams"])
        .arg(path)
        .output()
        .ok()?;
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let streams = val.get("streams")?.as_array()?;
    let mut vcodec = String::new();
    let mut w = 0u64;
    let mut h = 0u64;
    let mut asr = String::new();
    for st in streams {
        match st.get("codec_type").and_then(|c| c.as_str()) {
            Some("video") if vcodec.is_empty() => {
                vcodec = st
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                w = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
                h = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0);
            }
            Some("audio") if asr.is_empty() => {
                asr = st
                    .get("sample_rate")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            _ => {}
        }
    }
    if vcodec.is_empty() || w == 0 || h == 0 {
        return None;
    }
    Some((vcodec, w, h, asr))
}

fn can_use_fast_copy(project: &TimelineProject, ffprobe_path: Option<&Path>) -> bool {
    if project.clips.is_empty()
        || project.audio_tracks.iter().any(|a| !a.muted)
        || !project.overlays.is_empty()
        || !project.media_overlays.is_empty()
    {
        return false;
    }
    if project
        .transitions
        .iter()
        .any(|t| !t.kind.eq_ignore_ascii_case("none") && t.duration_secs > 0.01)
    {
        return false;
    }
    let clips_clean = project.clips.iter().all(|c| {
        c.kind == ClipKind::Video
            && c.in_secs <= 0.01
            && c.out_secs <= 0.01
            && (c.speed - 1.0).abs() < 0.01
            && !c.reverse
            && (c.volume - 1.0).abs() < 0.01
            && !c.muted
            && c.crop.is_none()
            && c.ken_burns_start.is_none()
            && c.ken_burns_end.is_none()
            && c.rotate % 360 == 0
            && !c.flip_h
            && !c.flip_v
            && c.color_filter == VideoColorFilter::None
            && c.brightness.abs() < 0.01
            && (c.contrast - 1.0).abs() < 0.01
            && (c.saturation - 1.0).abs() < 0.01
            && !c.vignette
    });
    if !clips_clean {
        return false;
    }
    if project.clips.len() > 1 {
        let Some(first_sig) =
            probe_stream_signature(Path::new(&project.clips[0].path), ffprobe_path)
        else {
            return false;
        };
        for c in project.clips.iter().skip(1) {
            if probe_stream_signature(Path::new(&c.path), ffprobe_path).as_ref() != Some(&first_sig)
            {
                return false;
            }
        }
    }
    true
}

struct TempWorkDir(PathBuf);

impl TempWorkDir {
    fn new() -> Result<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("wandel_editor_{}_{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Renders a multi-track `TimelineProject` to `output` with GPU hardware acceleration,
/// live progress reporting (`0.0..=100.0`), and cancellation support.
pub fn render_timeline_project<F>(
    project: &TimelineProject,
    output: &Path,
    hw: &HardwareCapabilities,
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<TimelineRenderResult>
where
    F: FnMut(f32, &str),
{
    let issues = validate_timeline_project(project);
    if !issues.is_empty() {
        return Err(WandelError::FfmpegFailed(issues.join(" | ")));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }

    on_progress(2.0, "Preparing timeline assets...");

    // Fast-path 1: Zero-re-encode lossless concat when clips are clean matching video cuts
    if can_use_fast_copy(project, ffprobe_path) {
        let tmp_dir = TempWorkDir::new()?;
        let list_path = tmp_dir.path().join("concat.txt");
        let mut list_txt = String::new();
        let mut total_dur = 0.0f64;
        for c in &project.clips {
            let p = Path::new(&c.path);
            let (d, _) = probe_media_info(p, ffprobe_path);
            total_dur += d;
            let escaped = c.path.replace('\'', "'\\''");
            list_txt.push_str(&format!("file '{}'\n", escaped));
        }
        std::fs::write(&list_path, list_txt)?;

        let mut cmd = Command::new(ffmpeg_path);
        hide_window(&mut cmd);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(&list_path)
        .args(["-c", "copy"]);
        if project.branding.embed_wandel_branding {
            if !project.branding.creator_name.trim().is_empty() {
                cmd.args([
                    "-metadata",
                    &format!("artist={}", project.branding.creator_name.trim()),
                ]);
            }
            if !project.branding.copyright.trim().is_empty() {
                cmd.args([
                    "-metadata",
                    &format!("copyright={}", project.branding.copyright.trim()),
                ]);
            }
            if !project.branding.credit.trim().is_empty() {
                cmd.args([
                    "-metadata",
                    &format!("comment={}", project.branding.credit.trim()),
                ]);
            }
            cmd.args(["-metadata", "encoder=Wandel"]);
            for ct in &project.branding.custom_tags {
                let k = ct.key.trim();
                let v = ct.value.trim();
                if !k.is_empty() && !v.is_empty() {
                    cmd.args(["-metadata", &format!("{k}={v}")]);
                }
            }
        }
        let out = cmd
            .args(["-movflags", "+faststart+use_metadata_tags"])
            .arg(output)
            .output()?;
        if out.status.success() {
            on_progress(100.0, "Completed (Lossless Fast-Copy)");
            let bytes = std::fs::metadata(output)?.len();
            return Ok(TimelineRenderResult {
                output_path: output.to_string_lossy().into_owned(),
                output_bytes: bytes,
                duration_secs: total_dur,
                used_fast_copy: true,
                encoder_used: "copy".into(),
            });
        }
        // If codecs mismatched, fall through cleanly to full normalized GPU render!
    }

    let w = (project.width.clamp(320, 3840) / 2) * 2;
    let h = (project.height.clamp(240, 2160) / 2) * 2;
    let fps = project.fps.clamp(15, 60);
    let tmp_dir = TempWorkDir::new()?;

    // Parallel asset preparation: render title cards & overlay PNGs + probe video clips
    let prepared_clips: Vec<(PathBuf, f64, bool, bool)> = project
        .clips
        .par_iter()
        .enumerate()
        .map(|(i, clip)| -> Result<(PathBuf, f64, bool, bool)> {
            match clip.kind {
                ClipKind::TitleCard => {
                    let p = tmp_dir.path().join(format!("title_{i}.png"));
                    render_title_card_png(
                        clip.title_text.as_deref().unwrap_or("Title"),
                        clip.subtitle_text.as_deref(),
                        clip.bg_hex.as_deref().unwrap_or("#0f172a"),
                        clip.accent_hex.as_deref().unwrap_or("#6366f1"),
                        w,
                        h,
                        &p,
                    )?;
                    Ok((p, clip.duration_secs.clamp(0.5, 30.0), false, true))
                }
                ClipKind::Image => {
                    let p = PathBuf::from(&clip.path);
                    Ok((p, clip.duration_secs.clamp(0.5, 30.0), false, true))
                }
                ClipKind::Video => {
                    let p = PathBuf::from(&clip.path);
                    let (src_dur, has_audio) = probe_media_info(&p, ffprobe_path);
                    let start = clip.in_secs.clamp(0.0, (src_dur - 0.1).max(0.0));
                    let end = if clip.out_secs > start + 0.05 {
                        clip.out_secs.min(src_dur)
                    } else {
                        src_dur
                    };
                    let speed = f64::from(clip.speed.clamp(0.25, 4.0));
                    let eff_dur = ((end - start).max(0.1)) / speed;
                    Ok((p, eff_dur, has_audio && !clip.muted, false))
                }
            }
        })
        .collect::<Result<Vec<_>>>()?;

    let prepared_overlays: Vec<(PathBuf, f64, f64)> = project
        .overlays
        .par_iter()
        .enumerate()
        .filter(|(_, o)| !o.text.trim().is_empty() && o.end_secs > o.start_secs)
        .map(|(i, ov)| -> Result<(PathBuf, f64, f64)> {
            let p = tmp_dir.path().join(format!("overlay_{i}.png"));
            render_styled_overlay_png(
                w,
                h,
                &ov.text,
                ov.position.as_deref().unwrap_or("bottom"),
                ov.font_size.unwrap_or(36),
                ov.color_hex.as_deref().unwrap_or("#ffffff"),
                ov.bg_hex.as_deref().unwrap_or("#0f172a"),
                ov.opacity.unwrap_or(0.92),
                &p,
            )?;
            Ok((p, ov.start_secs.max(0.0), ov.end_secs))
        })
        .collect::<Result<Vec<_>>>()?;

    let active_media_overlays: Vec<(&TimelineMediaOverlay, bool)> = project
        .media_overlays
        .iter()
        .filter(|m| !m.path.trim().is_empty() && m.end_secs > m.start_secs + 0.05)
        .map(|m| {
            let is_video = m.kind.eq_ignore_ascii_case("video");
            let has_audio = if is_video && !m.muted {
                probe_media_info(Path::new(&m.path), ffprobe_path).1
            } else {
                false
            };
            (m, has_audio)
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return Err(WandelError::Cancelled);
    }

    on_progress(8.0, "Building GPU render graph...");

    let mut cmd = Command::new(ffmpeg_path);
    hide_window(&mut cmd);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);

    // Register inputs: 0..N clips, then overlays, then audio tracks
    let clip_count = prepared_clips.len();
    for (i, (path, eff_dur, _, is_still)) in prepared_clips.iter().enumerate() {
        let clip = &project.clips[i];
        if *is_still {
            cmd.args([
                "-loop",
                "1",
                "-t",
                &format!("{:.3}", eff_dur),
                "-framerate",
                &fps.to_string(),
                "-i",
            ])
            .arg(path);
        } else {
            if clip.in_secs > 0.01 {
                cmd.args(["-ss", &format!("{:.3}", clip.in_secs)]);
            }
            if clip.out_secs > clip.in_secs + 0.05 {
                cmd.args(["-t", &format!("{:.3}", clip.out_secs - clip.in_secs)]);
            }
            cmd.arg("-i").arg(path);
        }
    }

    let overlay_start_idx = clip_count;
    for (ov_path, _, _) in &prepared_overlays {
        cmd.arg("-i").arg(ov_path);
    }

    let media_overlay_start_idx = overlay_start_idx + prepared_overlays.len();
    for (mo, _) in &active_media_overlays {
        let dur = (mo.end_secs - mo.start_secs).max(0.1);
        if mo.kind.eq_ignore_ascii_case("video") {
            cmd.args(["-t", &format!("{dur:.3}"), "-i"]).arg(&mo.path);
        } else {
            cmd.args([
                "-loop",
                "1",
                "-t",
                &format!("{dur:.3}"),
                "-framerate",
                &fps.to_string(),
                "-i",
            ])
            .arg(&mo.path);
        }
    }

    let audio_start_idx = media_overlay_start_idx + active_media_overlays.len();
    let active_audio_tracks: Vec<(&TimelineAudioTrack, f64)> = project
        .audio_tracks
        .iter()
        .filter(|at| !at.muted && !at.path.trim().is_empty())
        .map(|at| {
            let (src_dur, _) = probe_media_info(Path::new(&at.path), ffprobe_path);
            let trim_in = at.trim_in_secs.clamp(0.0, (src_dur - 0.05).max(0.0));
            let eff_dur = if at.trim_out_secs > trim_in + 0.05 {
                (at.trim_out_secs.min(src_dur) - trim_in).max(0.1)
            } else {
                (src_dur - trim_in).max(0.1)
            };
            (at, eff_dur)
        })
        .collect();
    for (at, eff_dur) in &active_audio_tracks {
        if at.trim_in_secs > 0.01 {
            cmd.args(["-ss", &format!("{:.3}", at.trim_in_secs)]);
        }
        if at.trim_out_secs > at.trim_in_secs + 0.05 {
            cmd.args(["-t", &format!("{eff_dur:.3}")]);
        }
        cmd.arg("-i").arg(&at.path);
    }

    let mut filters: Vec<String> = Vec::new();

    // Per-clip video & audio normalization
    for (i, (_, eff_dur, has_audio, is_still)) in prepared_clips.iter().enumerate() {
        let clip = &project.clips[i];
        let mut vf: Vec<String> = Vec::new();

        if let Some(crop) = clip.crop.as_ref() {
            let x = crop.x.clamp(0.0, 0.98);
            let y = crop.y.clamp(0.0, 0.98);
            let cw = crop.width.clamp(0.02, 1.0 - x);
            let ch = crop.height.clamp(0.02, 1.0 - y);
            vf.push(format!(
                "crop=trunc(iw*{cw:.5}/2)*2:trunc(ih*{ch:.5}/2)*2:trunc(iw*{x:.5}/2)*2:trunc(ih*{y:.5}/2)*2"
            ));
        }
        match clip.rotate % 360 {
            90 => vf.push("transpose=1".into()),
            180 => vf.push("hflip,vflip".into()),
            270 => vf.push("transpose=2".into()),
            _ => {}
        }
        if clip.flip_h {
            vf.push("hflip".into());
        }
        if clip.flip_v {
            vf.push("vflip".into());
        }
        if let Some(cf) = clip.color_filter.ffmpeg_filter() {
            vf.push(cf.to_string());
        }
        if clip.brightness.abs() > 0.01
            || (clip.contrast - 1.0).abs() > 0.01
            || (clip.saturation - 1.0).abs() > 0.01
        {
            vf.push(format!(
                "eq=brightness={:.2}:contrast={:.2}:saturation={:.2}",
                clip.brightness.clamp(-1.0, 1.0),
                clip.contrast.clamp(0.2, 2.0),
                clip.saturation.clamp(0.0, 3.0)
            ));
        }
        if clip.vignette {
            vf.push("vignette=angle=PI/4".into());
        }

        if let (Some(kb_start), Some(kb_end)) =
            (clip.ken_burns_start.as_ref(), clip.ken_burns_end.as_ref())
        {
            // Smooth animated Start -> End crop/zoom (works for both photos & videos)
            let d = eff_dur.max(0.2);
            let sx = kb_start.x.clamp(0.0, 0.95);
            let sy = kb_start.y.clamp(0.0, 0.95);
            let sw = kb_start.width.clamp(0.05, 1.0 - sx);
            let sh = kb_start.height.clamp(0.05, 1.0 - sy);
            let ex = kb_end.x.clamp(0.0, 0.95);
            let ey = kb_end.y.clamp(0.0, 0.95);
            let ew = kb_end.width.clamp(0.05, 1.0 - ex);
            let eh = kb_end.height.clamp(0.05, 1.0 - ey);
            let total_frames = ((d * f64::from(fps)).round() as u32).max(2);
            let z0 = (1.0 / sw.min(sh)).clamp(1.0, 4.0);
            let z1 = (1.0 / ew.min(eh)).clamp(1.0, 4.0);
            let d_frames = if *is_still { total_frames } else { 1 };
            vf.push(format!(
                "scale=2*{w}:2*{h}:force_original_aspect_ratio=increase,crop=2*{w}:2*{h},zoompan=z='{z0:.3}+({z1:.3}-{z0:.3})*min(1,on/{total_frames})':x='iw*({sx:.4}+({ex:.4}-{sx:.4})*min(1,on/{total_frames}))':y='ih*({sy:.4}+({ey:.4}-{sy:.4})*min(1,on/{total_frames}))':d={d_frames}:s={w}x{h}:fps={fps}"
            ));
        } else if *is_still && clip.ken_burns != KenBurnsPreset::None {
            let total_frames = ((eff_dur * f64::from(fps)).round() as u32).max(2);
            let zp = match clip.ken_burns {
                KenBurnsPreset::ZoomIn => format!(
                    "scale=2*{w}:2*{h}:force_original_aspect_ratio=increase,crop=2*{w}:2*{h},zoompan=z='min(1.18,1+0.18*on/{total_frames})':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d={total_frames}:s={w}x{h}:fps={fps}"
                ),
                KenBurnsPreset::ZoomOut => format!(
                    "scale=2*{w}:2*{h}:force_original_aspect_ratio=increase,crop=2*{w}:2*{h},zoompan=z='max(1.0,1.18-0.18*on/{total_frames})':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d={total_frames}:s={w}x{h}:fps={fps}"
                ),
                KenBurnsPreset::PanLeft => format!(
                    "scale=2*{w}:2*{h}:force_original_aspect_ratio=increase,crop=2*{w}:2*{h},zoompan=z=1.12:x='(iw-iw/zoom)*(1-on/{total_frames})':y='ih/2-(ih/zoom/2)':d={total_frames}:s={w}x{h}:fps={fps}"
                ),
                KenBurnsPreset::PanRight => format!(
                    "scale=2*{w}:2*{h}:force_original_aspect_ratio=increase,crop=2*{w}:2*{h},zoompan=z=1.12:x='(iw-iw/zoom)*(on/{total_frames})':y='ih/2-(ih/zoom/2)':d={total_frames}:s={w}x{h}:fps={fps}"
                ),
                KenBurnsPreset::None => String::new(),
            };
            vf.push(zp);
        } else {
            vf.push(format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black"
            ));
        }

        if !*is_still && (clip.speed - 1.0).abs() > 0.01 {
            let spd = f64::from(clip.speed.clamp(0.25, 4.0));
            vf.push(format!("setpts=PTS/{spd:.4}"));
        }
        if !*is_still && clip.reverse {
            vf.push("reverse".into());
        }
        vf.push(format!(
            "fps={fps},setsar=1,format=yuv420p,settb=AVTB,setpts=PTS-STARTPTS"
        ));
        filters.push(format!("[{i}:v:0]{}[v{i}]", vf.join(",")));

        // Normalized stereo 48kHz audio per clip (silent track if photo/title/muted)
        if *has_audio {
            let mut af: Vec<String> = vec![
                "aresample=48000".into(),
                "aformat=sample_fmts=fltp:channel_layouts=stereo".into(),
            ];
            let spd = clip.speed.clamp(0.25, 4.0);
            if (spd - 1.0).abs() > 0.01 {
                if spd < 0.5 {
                    af.push(format!("atempo=0.5,atempo={:.4}", spd / 0.5));
                } else if spd > 2.0 {
                    af.push(format!("atempo=2.0,atempo={:.4}", spd / 2.0));
                } else {
                    af.push(format!("atempo={:.4}", spd));
                }
            }
            if (clip.volume - 1.0).abs() > 0.01 {
                af.push(format!("volume={:.3}", clip.volume.clamp(0.0, 2.0)));
            }
            if clip.reverse {
                af.push("areverse".into());
            }
            af.push("asetpts=PTS-STARTPTS".into());
            filters.push(format!("[{i}:a:0]{}[a{i}]", af.join(",")));
        } else {
            filters.push(format!(
                "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=0:{eff_dur:.3},asetpts=PTS-STARTPTS[a{i}]"
            ));
        }
    }

    // Chain clips with per-cut transitions (xfade + acrossfade) or hard cuts
    let mut cur_v = "[v0]".to_string();
    let mut cur_a = "[a0]".to_string();
    let mut running_dur = prepared_clips[0].1;

    for (i, (_, next_dur, _, _)) in prepared_clips.iter().enumerate().skip(1) {
        let next_dur = *next_dur;
        let trans = project.transitions.get(i - 1);
        let raw_kind = trans.map(|t| t.kind.as_str()).unwrap_or("none");
        let is_hard_cut = raw_kind.eq_ignore_ascii_case("none")
            || trans.map(|t| t.duration_secs <= 0.05).unwrap_or(true);

        let out_v = format!("[vx{i}]");
        let out_a = format!("[ax{i}]");

        if is_hard_cut {
            filters.push(format!("{cur_v}[v{i}]concat=n=2:v=1:a=0{out_v}"));
            filters.push(format!("{cur_a}[a{i}]concat=n=2:v=0:a=1{out_a}"));
            running_dur += next_dur;
        } else {
            let td_req = trans.map(|t| t.duration_secs).unwrap_or(0.75);
            let max_td = (running_dur.min(next_dur) * 0.45).max(0.05);
            let td = td_req.clamp(0.1, max_td);
            let offset = (running_dur - td).max(0.0);
            let t_id = sanitize_transition_id(raw_kind);
            filters.push(format!(
                "{cur_v}[v{i}]xfade=transition={t_id}:duration={td:.3}:offset={offset:.3}{out_v}"
            ));
            filters.push(format!(
                "{cur_a}[a{i}]acrossfade=d={td:.3}:c1=tri:c2=tri{out_a}"
            ));
            running_dur = offset + next_dur;
        }

        cur_v = out_v;
        cur_a = out_a;
    }

    // Track V2: Picture-in-Picture, B-Roll Video & Logo Overlays
    let mut media_overlay_audio_labels: Vec<String> = Vec::new();
    for (idx, (mo, has_audio)) in active_media_overlays.iter().enumerate() {
        let in_idx = media_overlay_start_idx + idx;
        let target_w = ((f64::from(w) * f64::from(mo.scale_percent.clamp(10.0, 100.0)) / 100.0)
            .round() as u32
            / 2
            * 2)
        .max(16);
        let px = ((f64::from(w) * f64::from(mo.x.clamp(0.0, 0.95))).round() as i32).max(0);
        let py = ((f64::from(h) * f64::from(mo.y.clamp(0.0, 0.95))).round() as i32).max(0);
        let st = mo.start_secs.max(0.0);
        let en = mo.end_secs.max(st + 0.05);
        let op = mo.opacity.clamp(0.05, 1.0);

        let mut ov_vf = vec![format!("scale={target_w}:-2"), "format=rgba".into()];
        if op < 0.99 {
            ov_vf.push(format!("colorchannelmixer=aa={op:.3}"));
        }
        ov_vf.push(format!("setpts=PTS-STARTPTS+{st:.3}/TB"));
        let prep_lbl = format!("[v2p{idx}]");
        filters.push(format!("[{in_idx}:v]{}{prep_lbl}", ov_vf.join(",")));

        let next_v = format!("[v2m{idx}]");
        filters.push(format!(
            "{cur_v}{prep_lbl}overlay={px}:{py}:enable='between(t,{st:.3},{en:.3})':eof_action=pass{next_v}"
        ));
        cur_v = next_v;

        if *has_audio {
            let delay_ms = (st * 1000.0).round() as u64;
            let mut af = vec![
                "aresample=48000".into(),
                "aformat=sample_fmts=fltp:channel_layouts=stereo".into(),
            ];
            if delay_ms > 0 {
                af.push(format!("adelay={delay_ms}|{delay_ms}"));
            }
            let albl = format!("[a2m{idx}]");
            filters.push(format!("[{in_idx}:a]{}{albl}", af.join(",")));
            media_overlay_audio_labels.push(albl);
        }
    }

    // Timed Text Overlays (Track T1)
    for (idx, (_, st, en)) in prepared_overlays.iter().enumerate() {
        let in_idx = overlay_start_idx + idx;
        let next_v = format!("[vov{idx}]");
        filters.push(format!(
            "{cur_v}[{in_idx}:v]overlay=0:0:enable='between(t,{st:.3},{en:.3})'{next_v}"
        ));
        cur_v = next_v;
    }

    // Independent Extracted / Music Audio Tracks (Track A1..An) + optional B-Roll audio & Auto-Ducking
    if !active_audio_tracks.is_empty() || !media_overlay_audio_labels.is_empty() {
        let duck_count = active_audio_tracks
            .iter()
            .filter(|(t, _)| t.duck_under_video)
            .count();
        let (main_a_lbl, mut sidechain_lbls) = if duck_count > 0 {
            let total_splits = duck_count + 1;
            let mut split_outs = vec!["[amain]".to_string()];
            let mut scs = Vec::with_capacity(duck_count);
            for k in 0..duck_count {
                let sc = format!("[asc{k}]");
                split_outs.push(sc.clone());
                scs.push(sc);
            }
            filters.push(format!(
                "{cur_a}asplit={total_splits}{}",
                split_outs.join("")
            ));
            ("[amain]".to_string(), scs)
        } else {
            (cur_a.clone(), Vec::new())
        };

        let mut mix_inputs = vec![main_a_lbl];
        mix_inputs.extend(media_overlay_audio_labels);

        for (idx, (at, eff_dur)) in active_audio_tracks.iter().enumerate() {
            let in_idx = audio_start_idx + idx;
            let delay_ms = (at.start_at_secs.max(0.0) * 1000.0).round() as u64;
            let af = build_audio_track_filters(at, *eff_dur, delay_ms);
            let lbl = format!("[amx{idx}]");
            filters.push(format!("[{in_idx}:a]{}{lbl}", af.join(",")));
            if at.duck_under_video {
                if let Some(sc_lbl) = sidechain_lbls.pop() {
                    let duck_lbl = format!("[aduck{idx}]");
                    filters.push(format!(
                        "{lbl}{sc_lbl}sidechaincompress=threshold=0.03:ratio=4:attack=30:release=300{duck_lbl}"
                    ));
                    mix_inputs.push(duck_lbl);
                    continue;
                }
            }
            mix_inputs.push(lbl);
        }
        filters.push(format!(
            "{}amix=inputs={}:duration=first:dropout_transition=2:normalize=0[afinal]",
            mix_inputs.join(""),
            mix_inputs.len()
        ));
        cur_a = "[afinal]".to_string();
    }

    let (encoder_used, enc_args) = pick_video_encoder(project, hw);
    cmd.args(["-filter_complex", &filters.join(";")])
        .args(["-map", &cur_v, "-map", &cur_a])
        .args(["-c:v", &encoder_used])
        .args(&enc_args)
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"]);
    if project.branding.embed_wandel_branding {
        if !project.branding.creator_name.trim().is_empty() {
            cmd.args([
                "-metadata",
                &format!("artist={}", project.branding.creator_name.trim()),
            ]);
        }
        if !project.branding.copyright.trim().is_empty() {
            cmd.args([
                "-metadata",
                &format!("copyright={}", project.branding.copyright.trim()),
            ]);
        }
        if !project.branding.credit.trim().is_empty() {
            cmd.args([
                "-metadata",
                &format!("comment={}", project.branding.credit.trim()),
            ]);
        }
        cmd.args(["-metadata", "encoder=Wandel"]);
        for ct in &project.branding.custom_tags {
            let k = ct.key.trim();
            let v = ct.value.trim();
            if !k.is_empty() && !v.is_empty() {
                cmd.args(["-metadata", &format!("{k}={v}")]);
            }
        }
    }
    cmd.args([
        "-movflags",
        "+faststart+use_metadata_tags",
        "-progress",
        "pipe:1",
        "-nostats",
    ])
    .arg(output)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd.spawn()?;
    let total_us = running_dur.max(0.1) * 1_000_000.0;
    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(std::result::Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(output);
                return Err(WandelError::Cancelled);
            }
            if let Some(us_str) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = us_str.trim().parse::<f64>() {
                    let pct = (10.0 + (us / total_us) * 89.0).clamp(10.0, 99.0) as f32;
                    on_progress(pct, &format!("Rendering with {}...", encoder_used));
                }
            }
        }
    }

    let out = child.wait_with_output()?;
    if !out.status.success() {
        let is_hw_enc = encoder_used != "libx264" && encoder_used != "libx265";
        if project.use_hardware_accel && is_hw_enc && !cancel.load(Ordering::Relaxed) {
            on_progress(
                10.0,
                &format!(
                    "{encoder_used} unavailable for this project, falling back to CPU encoder..."
                ),
            );
            let mut cpu_project = project.clone();
            cpu_project.use_hardware_accel = false;
            return render_timeline_project(
                &cpu_project,
                output,
                hw,
                ffmpeg_path,
                ffprobe_path,
                cancel,
                on_progress,
            );
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(WandelError::FfmpegFailed(format!(
            "Timeline render failed: {}",
            stderr.trim()
        )));
    }

    on_progress(100.0, "Export complete");
    let bytes = std::fs::metadata(output)?.len();
    Ok(TimelineRenderResult {
        output_path: output.to_string_lossy().into_owned(),
        output_bytes: bytes,
        duration_secs: running_dur,
        used_fast_copy: false,
        encoder_used,
    })
}
