use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use wandel_core::{
    compress_pdf, create_audio_waveform, create_comparison_image, create_contact_sheet,
    create_podcast_video, create_slideshow_video, create_sprite_sheet, create_video_storyboard,
    export_image_data_url, extract_color_palette, extract_pdf_images, extract_video_frames,
    find_duplicate_images, generate_icon_pack, generate_responsive_set, inspect_detailed_metadata,
    inspect_paths, merge_audio, merge_images_to_pdf, merge_pdfs, merge_videos, number_pdf_pages,
    probe_hardware, reorder_pdf_pages, rotate_pdf_pages, run_batch, scrub_pdf_metadata,
    split_image_grid, split_media_segments, split_pdf, stamp_pdf_text, AspectCrop, AudioFormat,
    ComparisonOptions, ContactSheetOptions, ConversionSettings, FrameGradient,
    HardwareCapabilities, ImageFilterPreset, ImageFormat, ImageSettings, JobItem, MediaKind,
    OutputSettings, PdfPageFit, Preset, ProgressEvent, ResizeMode, TextWatermarkSettings,
    VideoAspectReframe, VideoFormat, VideoPlaybackMode, VideoSettings, VideoTarget,
    WatermarkPosition,
};

/// Shared read-only server context initialized once at startup (avoids per-call FFmpeg probing).
pub struct McpContext {
    pub ffmpeg_path: Option<PathBuf>,
    pub ffprobe_path: Option<PathBuf>,
    pub hardware: HardwareCapabilities,
    pub allowed_dirs: Vec<PathBuf>,
}

impl McpContext {
    pub fn new(ffmpeg_path: Option<PathBuf>, ffprobe_path: Option<PathBuf>) -> Self {
        Self::with_allowed_dirs(ffmpeg_path, ffprobe_path, Vec::new())
    }

    pub fn with_allowed_dirs(
        ffmpeg_path: Option<PathBuf>,
        ffprobe_path: Option<PathBuf>,
        allowed_dirs: Vec<PathBuf>,
    ) -> Self {
        let hardware = probe_hardware(ffmpeg_path.as_deref(), ffprobe_path.as_deref());
        let canonical_dirs = allowed_dirs
            .into_iter()
            .map(|d| std::fs::canonicalize(&d).unwrap_or(d))
            .collect();
        Self {
            ffmpeg_path,
            ffprobe_path,
            hardware,
            allowed_dirs: canonical_dirs,
        }
    }

    /// Enforces `--allowed-dir` sandbox roots when configured.
    pub fn validate_path(&self, path: &Path) -> Result<(), String> {
        if self.allowed_dirs.is_empty() {
            return Ok(());
        }
        let resolved = resolve_for_sandbox(path);
        if self
            .allowed_dirs
            .iter()
            .any(|root| resolved.starts_with(root))
        {
            Ok(())
        } else {
            Err(format!(
                "Sandbox violation: path '{}' is outside allowed directories",
                path.display()
            ))
        }
    }

    pub fn validate_paths(&self, paths: &[PathBuf]) -> Result<(), String> {
        for p in paths {
            self.validate_path(p)?;
        }
        Ok(())
    }

    pub fn capabilities_json(&self) -> Value {
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "hardware": self.hardware,
            "sandboxed": !self.allowed_dirs.is_empty(),
            "allowedDirs": self.allowed_dirs,
            "presets": ["web", "high", "small"],
            "imageFormats": ["webp", "jpg", "png", "avif", "jxl", "heic", "gif", "tiff", "bmp", "ico"],
            "videoFormats": ["mp4", "h265", "webm", "av1", "mov", "mkv", "avi", "gif", "animated_webp"],
            "audioFormats": ["mp3", "aac", "opus", "wav", "flac"],
            "pdfPureRust": true
        })
    }
}

fn resolve_for_sandbox(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let mut tail = Vec::new();
    let mut cur = path;
    while let Some(name) = cur.file_name() {
        tail.push(name.to_os_string());
        if let Some(parent) = cur.parent() {
            if let Ok(canon_parent) = std::fs::canonicalize(parent) {
                let mut out = canon_parent;
                for seg in tail.into_iter().rev() {
                    out.push(seg);
                }
                return out;
            }
            cur = parent;
        } else {
            break;
        }
    }
    path.to_path_buf()
}

pub struct ToolCallOutcome {
    pub payload: Value,
    pub is_error: bool,
}

impl ToolCallOutcome {
    pub fn ok(payload: Value) -> Self {
        Self {
            payload,
            is_error: false,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            payload: json!({ "error": msg.into() }),
            is_error: true,
        }
    }

    pub fn to_mcp_result(&self) -> Value {
        let text = serde_json::to_string_pretty(&self.payload)
            .unwrap_or_else(|_| self.payload.to_string());
        json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": self.payload,
            "isError": self.is_error
        })
    }
}

pub fn execute_tool<F>(
    ctx: &McpContext,
    name: &str,
    args: &Value,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> ToolCallOutcome
where
    F: Fn(f64, f64, &str) + Send + Sync,
{
    if name == "wandel_pipeline" {
        return tool_pipeline(ctx, args, cancel, &on_progress);
    }
    execute_single_tool(ctx, name, args, cancel, &on_progress)
}

fn execute_single_tool(
    ctx: &McpContext,
    name: &str,
    args: &Value,
    cancel: Arc<AtomicBool>,
    on_progress: &(dyn Fn(f64, f64, &str) + Send + Sync),
) -> ToolCallOutcome {
    match name {
        "wandel_info" => ToolCallOutcome::ok(ctx.capabilities_json()),
        "wandel_inspect" => tool_inspect(ctx, args),
        "wandel_convert" => tool_convert(ctx, args, cancel, |p, t, m| on_progress(p, t, m)),
        "wandel_pdf_ops" => tool_pdf_ops(ctx, args),
        "wandel_image_tools" => tool_image_tools(ctx, args),
        "wandel_media_tools" => tool_media_tools(ctx, args),
        "wandel_audio_tags" => tool_audio_tags(ctx, args),
        "wandel_image_meta" => tool_image_meta(ctx, args),
        "wandel_video_meta" => tool_video_meta(ctx, args),
        "wandel_video_editor" => tool_video_editor(ctx, args, cancel),
        "wandel_tts" => tool_tts(ctx, args, cancel),
        other => ToolCallOutcome::err(format!("Unknown Wandel MCP tool: '{}'", other)),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
}

fn path_list_arg(args: &Value, key: &str) -> Vec<PathBuf> {
    args.get(key)
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

fn tool_inspect(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    let inputs = path_list_arg(args, "inputs");
    if inputs.is_empty() {
        return ToolCallOutcome::err("'inputs' must contain at least one file or directory path");
    }
    if let Err(e) = ctx.validate_paths(&inputs) {
        return ToolCallOutcome::err(e);
    }
    let detailed = args
        .get("detailed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let include_thumbs = args
        .get("includeThumbnails")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut files = inspect_paths(
        &inputs,
        ctx.ffmpeg_path.as_deref(),
        ctx.ffprobe_path.as_deref(),
    );
    if !include_thumbs {
        for f in &mut files {
            f.thumbnail_data_url = None;
        }
    }

    if detailed {
        let detailed_list: Vec<Value> = files
            .iter()
            .map(|f| {
                let meta =
                    inspect_detailed_metadata(&PathBuf::from(&f.path), ctx.ffprobe_path.as_deref());
                json!({
                    "file": f,
                    "detailed": meta
                })
            })
            .collect();
        ToolCallOutcome::ok(json!({
            "count": detailed_list.len(),
            "files": detailed_list
        }))
    } else {
        ToolCallOutcome::ok(json!({
            "count": files.len(),
            "files": files
        }))
    }
}

fn apply_target_format(settings: &mut ConversionSettings, to: &str) -> Result<(), String> {
    let lower = to.to_ascii_lowercase();
    if let Some(img_fmt) = ImageFormat::from_extension(&lower) {
        if !img_fmt.can_encode() {
            return Err(format!("Cannot encode to {}", img_fmt.display_name()));
        }
        settings.image.format = img_fmt;
        if lower == "gif" {
            settings.video.target = VideoTarget::Video(VideoFormat::Gif);
        }
        return Ok(());
    }

    match lower.as_str() {
        "mp4" | "h264" | "mp4_h264" => {
            settings.video.target = VideoTarget::Video(VideoFormat::Mp4H264)
        }
        "h265" | "hevc" | "mp4_h265" => {
            settings.video.target = VideoTarget::Video(VideoFormat::Mp4H265)
        }
        "webm" | "vp9" | "webm_vp9" => {
            settings.video.target = VideoTarget::Video(VideoFormat::WebmVp9)
        }
        "av1" | "webm_av1" => settings.video.target = VideoTarget::Video(VideoFormat::WebmAv1),
        "mov" => settings.video.target = VideoTarget::Video(VideoFormat::Mov),
        "mkv" => settings.video.target = VideoTarget::Video(VideoFormat::Mkv),
        "avi" => settings.video.target = VideoTarget::Video(VideoFormat::Avi),
        "awebp" | "animated_webp" => {
            settings.video.target = VideoTarget::Video(VideoFormat::AnimatedWebp)
        }
        "mp3" => settings.video.target = VideoTarget::Audio(AudioFormat::Mp3),
        "wav" => settings.video.target = VideoTarget::Audio(AudioFormat::Wav),
        "aac" | "m4a" => settings.video.target = VideoTarget::Audio(AudioFormat::Aac),
        "flac" => settings.video.target = VideoTarget::Audio(AudioFormat::Flac),
        "ogg" | "opus" => settings.video.target = VideoTarget::Audio(AudioFormat::Opus),
        _ => return Err(format!("Unknown target format: '{}'", to)),
    }
    Ok(())
}

fn parse_watermark_pos(s: Option<&str>) -> WatermarkPosition {
    match s.unwrap_or("bottom_right") {
        "top_left" => WatermarkPosition::TopLeft,
        "top_center" => WatermarkPosition::TopCenter,
        "top_right" => WatermarkPosition::TopRight,
        "middle_left" => WatermarkPosition::MiddleLeft,
        "center" => WatermarkPosition::Center,
        "middle_right" => WatermarkPosition::MiddleRight,
        "bottom_left" => WatermarkPosition::BottomLeft,
        "bottom_center" => WatermarkPosition::BottomCenter,
        "custom" => WatermarkPosition::Custom,
        _ => WatermarkPosition::BottomRight,
    }
}

fn parse_logo_watermark(
    ctx: &McpContext,
    val: &Value,
) -> Result<Option<wandel_core::WatermarkSettings>, String> {
    let Some(obj) = val.as_object() else {
        return Ok(None);
    };
    let Some(path_str) = obj.get("imagePath").and_then(|v| v.as_str()) else {
        return Ok(None);
    };
    let p = PathBuf::from(path_str);
    ctx.validate_path(&p)?;
    Ok(Some(wandel_core::WatermarkSettings {
        image_path: p,
        opacity: obj.get("opacity").and_then(|v| v.as_f64()).unwrap_or(0.8) as f32,
        scale_percent: obj
            .get("scalePercent")
            .and_then(|v| v.as_f64())
            .unwrap_or(18.0) as f32,
        margin_px: obj.get("marginPx").and_then(|v| v.as_u64()).unwrap_or(24) as u32,
        position: parse_watermark_pos(obj.get("position").and_then(|v| v.as_str())),
        custom_x: obj
            .get("customX")
            .and_then(|v| v.as_f64())
            .map(|v| v as f32),
        custom_y: obj
            .get("customY")
            .and_then(|v| v.as_f64())
            .map(|v| v as f32),
    }))
}

fn mime_for_ext(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "avif" => "image/avif",
        "jxl" => "image/jxl",
        "heic" | "heif" => "image/heic",
        "gif" => "image/gif",
        "tiff" | "tif" => "image/tiff",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "aac" | "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

fn ext_from_mime(mime: &str) -> &'static str {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/avif" => "avif",
        "image/jxl" => "jxl",
        "image/heic" | "image/heif" => "heic",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/svg+xml" => "svg",
        "application/pdf" => "pdf",
        _ => "png",
    }
}

fn decode_inline_input(
    raw_b64: &str,
    input_name: Option<&str>,
) -> Result<(PathBuf, PathBuf), String> {
    use base64::Engine as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);

    let (mime_ext, payload) = if let Some(rest) = raw_b64.strip_prefix("data:") {
        if let Some((meta, data)) = rest.split_once(',') {
            let mime = meta.split(';').next().unwrap_or("image/png");
            (Some(ext_from_mime(mime)), data)
        } else {
            (None, raw_b64)
        }
    } else {
        (None, raw_b64)
    };

    let cleaned: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|e| format!("Invalid inputBase64 data: {}", e))?;
    if bytes.is_empty() {
        return Err("inputBase64 decoded to 0 bytes".into());
    }

    let file_name = match input_name.filter(|s| !s.trim().is_empty()) {
        Some(n) => {
            let base = Path::new(n)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("attachment.png");
            if Path::new(base).extension().is_some() {
                base.to_string()
            } else {
                format!("{}.{}", base, mime_ext.unwrap_or("png"))
            }
        }
        None => format!("attachment.{}", mime_ext.unwrap_or("png")),
    };

    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_dir = std::env::temp_dir().join(format!("wandel_mcp_{}_{}", std::process::id(), seq));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed to create temp dir: {}", e))?;
    let tmp_file = tmp_dir.join(file_name);
    std::fs::write(&tmp_file, &bytes)
        .map_err(|e| format!("Failed to write temp input file: {}", e))?;
    Ok((tmp_dir, tmp_file))
}

fn tool_convert<F>(
    ctx: &McpContext,
    args: &Value,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> ToolCallOutcome
where
    F: Fn(f64, f64, &str) + Send + Sync,
{
    let mut inputs = path_list_arg(args, "inputs");
    let mut inline_temp_dir: Option<PathBuf> = None;
    let has_inline = str_arg(args, "inputBase64").is_some();

    if let Some(raw_b64) = str_arg(args, "inputBase64") {
        match decode_inline_input(raw_b64, str_arg(args, "inputName")) {
            Ok((tmp_dir, tmp_file)) => {
                inputs.push(tmp_file);
                inline_temp_dir = Some(tmp_dir);
            }
            Err(e) => return ToolCallOutcome::err(e),
        }
    }

    if inputs.is_empty() {
        return ToolCallOutcome::err(
            "Provide at least one path in 'inputs' or an inline file via 'inputBase64'",
        );
    }
    if !has_inline {
        if let Err(e) = ctx.validate_paths(&inputs) {
            return ToolCallOutcome::err(e);
        }
    } else if inputs.len() > 1 {
        if let Err(e) = ctx.validate_paths(&inputs[..inputs.len() - 1]) {
            if let Some(dir) = inline_temp_dir.take() {
                let _ = std::fs::remove_dir_all(dir);
            }
            return ToolCallOutcome::err(e);
        }
    }
    if let Some(out_dir) = str_arg(args, "outputDir") {
        if let Err(e) = ctx.validate_path(Path::new(out_dir)) {
            if let Some(dir) = inline_temp_dir.take() {
                let _ = std::fs::remove_dir_all(dir);
            }
            return ToolCallOutcome::err(e);
        }
    }

    let return_base64 = args
        .get("returnBase64")
        .and_then(|v| v.as_bool())
        .unwrap_or(has_inline && str_arg(args, "outputDir").is_none());

    let mut settings = match str_arg(args, "preset") {
        Some("web" | "web_optimized") => Preset::WebOptimized.to_settings(),
        Some("high" | "high_quality") => Preset::HighQuality.to_settings(),
        Some("small" | "small_size") => Preset::SmallSize.to_settings(),
        Some(other) => {
            return ToolCallOutcome::err(format!(
                "Unknown preset '{}'. Use web, high, or small.",
                other
            ));
        }
        None => ConversionSettings::default(),
    };

    if let Some(to) = str_arg(args, "to") {
        if let Err(e) = apply_target_format(&mut settings, to) {
            return ToolCallOutcome::err(e);
        }
    }

    if let Some(q) = args.get("quality").and_then(|v| v.as_u64()) {
        let clamped = (q as u8).clamp(1, 100);
        settings.image.quality = clamped;
        settings.video.quality = clamped;
    }
    if let Some(v) = args.get("lossless").and_then(|v| v.as_bool()) {
        settings.image.lossless = v;
    }

    let max_w = args
        .get("maxWidth")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    let max_h = args
        .get("maxHeight")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    let exact_w = args
        .get("exactWidth")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    let exact_h = args
        .get("exactHeight")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    if let (Some(w), Some(h)) = (exact_w, exact_h) {
        let mode = ResizeMode::Exact {
            width: w,
            height: h,
            keep_aspect_ratio: args
                .get("keepAspectRatio")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        };
        settings.image.resize = mode.clone();
        settings.video.resize = mode;
    } else if let Some(pct) = args.get("percent").and_then(|v| v.as_f64()) {
        let mode = ResizeMode::Percentage {
            percent: pct as f32,
        };
        settings.image.resize = mode.clone();
        settings.video.resize = mode;
    } else if max_w.is_some() || max_h.is_some() {
        let mode = ResizeMode::MaxDimensions {
            width: max_w,
            height: max_h,
        };
        settings.image.resize = mode.clone();
        settings.video.resize = mode;
    }
    if let Some(nu) = args.get("neverUpscale").and_then(|v| v.as_bool()) {
        settings.image.never_upscale = nu;
        settings.video.never_upscale = nu;
    }

    if let Some(keep) = args.get("keepMetadata").and_then(|v| v.as_bool()) {
        settings.image.strip_metadata = !keep;
        settings.video.strip_metadata = !keep;
    }
    if let Some(no_hw) = args.get("noHw").and_then(|v| v.as_bool()) {
        settings.video.use_hardware_accel = !no_hw;
    }
    if let Some(t) = args.get("threads").and_then(|v| v.as_u64()) {
        settings.max_cpu_threads = Some(t as usize);
    }
    settings.image.target_size_kb = args
        .get("targetKb")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32);
    settings.video.target_size_mb = args
        .get("targetMb")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32);
    if let Some(rot) = args.get("rotate").and_then(|v| v.as_u64()) {
        settings.image.rotate = rot as u16;
        settings.video.rotate = rot as u16;
    }
    if let Some(v) = args.get("flipH").and_then(|v| v.as_bool()) {
        settings.image.flip_horizontal = v;
        settings.video.flip_horizontal = v;
    }
    if let Some(v) = args.get("flipV").and_then(|v| v.as_bool()) {
        settings.image.flip_vertical = v;
    }
    if let Some(c) = str_arg(args, "crop") {
        settings.image.crop_aspect = match c {
            "1:1" => Some(AspectCrop::Square1x1),
            "16:9" => Some(AspectCrop::Landscape16x9),
            "9:16" => Some(AspectCrop::Portrait9x16),
            "4:3" => Some(AspectCrop::Standard4x3),
            "3:2" => Some(AspectCrop::Photo3x2),
            other => return ToolCallOutcome::err(format!("Unknown crop ratio '{}'", other)),
        };
    }
    if let Some(c) = str_arg(args, "padAspect") {
        settings.image.pad_aspect = match c {
            "1:1" => Some(AspectCrop::Square1x1),
            "16:9" => Some(AspectCrop::Landscape16x9),
            "9:16" => Some(AspectCrop::Portrait9x16),
            "4:3" => Some(AspectCrop::Standard4x3),
            "3:2" => Some(AspectCrop::Photo3x2),
            other => return ToolCallOutcome::err(format!("Unknown padAspect '{}'", other)),
        };
    }
    if let Some(cc) = args.get("customCrop") {
        if let (Some(x), Some(y), Some(width), Some(height)) = (
            cc.get("x").and_then(|v| v.as_f64()),
            cc.get("y").and_then(|v| v.as_f64()),
            cc.get("width").and_then(|v| v.as_f64()),
            cc.get("height").and_then(|v| v.as_f64()),
        ) {
            settings.image.custom_crop = Some(wandel_core::NormalizedCrop {
                x: x as f32,
                y: y as f32,
                width: width as f32,
                height: height as f32,
            });
        }
    }
    if let Some(v) = args.get("autoTrim").and_then(|v| v.as_bool()) {
        settings.image.auto_trim_border = v;
    }
    if let Some(tol) = args.get("trimTolerance").and_then(|v| v.as_u64()) {
        settings.image.auto_trim_tolerance = (tol as u8).min(64);
    }
    if let Some(r) = args.get("cornerRadiusPercent").and_then(|v| v.as_f64()) {
        settings.image.corner_radius_percent = (r as f32).clamp(0.0, 50.0);
    }
    if let Some(v) = args.get("grayscale").and_then(|v| v.as_bool()) {
        settings.image.grayscale = v;
    }
    if let Some(v) = args.get("sharpen").and_then(|v| v.as_bool()) {
        settings.image.sharpen = v;
    }
    if let Some(v) = args.get("autoLevels").and_then(|v| v.as_bool()) {
        settings.image.auto_levels = v;
    }
    if let Some(s) = args.get("blurSigma").and_then(|v| v.as_f64()) {
        settings.image.blur_sigma = (s as f32).clamp(0.0, 20.0);
    }
    if let Some(p) = args.get("pixelateBlock").and_then(|v| v.as_u64()) {
        settings.image.pixelate_block = (p as u32).min(32);
    }
    if let Some(vg) = args.get("vignetteStrength").and_then(|v| v.as_f64()) {
        settings.image.vignette_strength = (vg as f32).clamp(0.0, 1.0);
    }
    if let Some(b) = args.get("brightness").and_then(|v| v.as_i64()) {
        settings.image.brightness = (b as i32).clamp(-100, 100);
    }
    if let Some(c) = args.get("contrast").and_then(|v| v.as_f64()) {
        settings.image.contrast = (c as f32).clamp(-100.0, 100.0);
    }
    if let Some(sat) = args.get("saturation").and_then(|v| v.as_f64()) {
        settings.image.saturation = (sat as f32).clamp(-100.0, 100.0);
    }
    if let Some(temp) = args.get("temperature").and_then(|v| v.as_f64()) {
        settings.image.temperature = (temp as f32).clamp(-100.0, 100.0);
    }
    if let Some(tint) = args.get("tint").and_then(|v| v.as_f64()) {
        settings.image.tint = (tint as f32).clamp(-100.0, 100.0);
    }
    if let Some(ev) = args.get("exposure").and_then(|v| v.as_f64()) {
        settings.image.exposure = (ev as f32).clamp(-2.0, 2.0);
    }
    if let Some(sh) = args.get("shadows").and_then(|v| v.as_f64()) {
        settings.image.shadows = (sh as f32).clamp(-100.0, 100.0);
    }
    if let Some(hi) = args.get("highlights").and_then(|v| v.as_f64()) {
        settings.image.highlights = (hi as f32).clamp(-100.0, 100.0);
    }
    if let Some(cl) = args.get("clarity").and_then(|v| v.as_f64()) {
        settings.image.clarity = (cl as f32).clamp(-100.0, 100.0);
    }
    if let Some(gr) = args.get("grainStrength").and_then(|v| v.as_f64()) {
        settings.image.grain_strength = (gr as f32).clamp(0.0, 1.0);
    }
    if let Some(hue) = args.get("hueShift").and_then(|v| v.as_f64()) {
        settings.image.hue_shift = (hue as f32).clamp(-180.0, 180.0);
    }
    if let Some(hal) = args.get("halationStrength").and_then(|v| v.as_f64()) {
        settings.image.halation_strength = (hal as f32).clamp(0.0, 1.0);
    }
    if let Some(ca) = args.get("chromaticAberrationPx").and_then(|v| v.as_u64()) {
        settings.image.chromatic_aberration_px = (ca as u32).min(12);
    }
    if let Some(dh) = args.get("dehaze").and_then(|v| v.as_f64()) {
        settings.image.dehaze = (dh as f32).clamp(0.0, 100.0);
    }
    if let Some(bp) = args.get("borderPx").and_then(|v| v.as_u64()) {
        settings.image.border_px = (bp as u32).min(400);
    }
    if let Some(bh) = str_arg(args, "borderHex") {
        let trimmed = bh.trim();
        if !trimmed.is_empty() {
            settings.image.border_hex = Some(trimmed.to_string());
        }
    }
    if let Some(fr) = args.get("fineRotateDeg").and_then(|v| v.as_f64()) {
        settings.image.fine_rotate_deg = (fr as f32).clamp(-45.0, 45.0);
    }
    if let Some(ts) = args.get("tiltShift").and_then(|v| v.as_f64()) {
        settings.image.tilt_shift = (ts as f32).clamp(0.0, 1.0);
    }
    if let Some(ch) = args.get("colorSplashHue").and_then(|v| v.as_f64()) {
        settings.image.color_splash_hue = Some((ch as f32).rem_euclid(360.0));
    }
    if let Some(ct) = args.get("colorSplashTolerance").and_then(|v| v.as_f64()) {
        settings.image.color_splash_tolerance = (ct as f32).clamp(5.0, 90.0);
    }
    if let Some(pl) = args.get("posterizeLevels").and_then(|v| v.as_u64()) {
        settings.image.posterize_levels = (pl as u8).min(16);
    }
    if let Some(og) = args.get("ortonGlow").and_then(|v| v.as_f64()) {
        settings.image.orton_glow = (og as f32).clamp(0.0, 1.0);
    }
    if let Some(sk) = args.get("sketchStrength").and_then(|v| v.as_f64()) {
        settings.image.sketch_strength = (sk as f32).clamp(0.0, 1.0);
    }
    if let Some(ht) = args.get("halftoneDotPx").and_then(|v| v.as_u64()) {
        settings.image.halftone_dot_px = (ht as u32).min(24);
    }
    if let Some(rb) = args.get("radialBlur").and_then(|v| v.as_f64()) {
        settings.image.radial_blur = (rb as f32).clamp(0.0, 1.0);
    }
    if let Some(sol) = args.get("solarizeThreshold").and_then(|v| v.as_u64()) {
        settings.image.solarize_threshold = (sol as u8).min(224);
    }
    if let Some(emb) = args.get("embossStrength").and_then(|v| v.as_f64()) {
        settings.image.emboss_strength = (emb as f32).clamp(0.0, 1.0);
    }
    if let Some(op) = args.get("oilPaintRadius").and_then(|v| v.as_u64()) {
        settings.image.oil_paint_radius = (op as u32).clamp(0, 6);
    }
    if let Some(th) = args.get("thermalStrength").and_then(|v| v.as_f64()) {
        settings.image.thermal_strength = (th as f32).clamp(0.0, 1.0);
    }
    if let Some(dl) = args.get("ditherLevels").and_then(|v| v.as_u64()) {
        let dl_u8 = dl as u8;
        settings.image.dither_levels = if dl_u8 >= 2 { dl_u8.clamp(2, 16) } else { 0 };
    }
    if let Some(cy) = args.get("cyanotypeStrength").and_then(|v| v.as_f64()) {
        settings.image.cyanotype_strength = (cy as f32).clamp(0.0, 1.0);
    }
    if let Some(an) = args.get("anaglyphPx").and_then(|v| v.as_u64()) {
        let an_u32 = an as u32;
        settings.image.anaglyph_px = if an_u32 >= 2 { an_u32.clamp(2, 24) } else { 0 };
    }
    if let Some(ne) = args.get("neonEdges").and_then(|v| v.as_f64()) {
        settings.image.neon_edges = (ne as f32).clamp(0.0, 1.0);
    }
    if let Some(k) = args.get("kaleidoscope").and_then(|v| v.as_bool()) {
        settings.image.kaleidoscope = k;
    }
    if let Some(st) = args.get("stencilThreshold").and_then(|v| v.as_u64()) {
        let st_u8 = st as u8;
        settings.image.stencil_threshold = if st_u8 >= 32 { st_u8.clamp(32, 224) } else { 0 };
    }
    if let Some(sl) = args.get("scanlines").and_then(|v| v.as_f64()) {
        settings.image.scanlines = (sl as f32).clamp(0.0, 1.0);
    }
    if let Some(cs) = str_arg(args, "channelSwap") {
        settings.image.channel_swap = match cs {
            "rbg" => wandel_core::ChannelSwapMode::Rbg,
            "grb" => wandel_core::ChannelSwapMode::Grb,
            "bgr" => wandel_core::ChannelSwapMode::Bgr,
            "infrared" => wandel_core::ChannelSwapMode::Infrared,
            _ => wandel_core::ChannelSwapMode::None,
        };
    }
    if let Some(v) = args.get("autoWhiteBalance").and_then(|v| v.as_bool()) {
        settings.image.auto_white_balance = v;
    }
    if let Some(ll) = args.get("lightLeak").and_then(|v| v.as_f64()) {
        settings.image.light_leak = (ll as f32).clamp(0.0, 1.0);
    }
    if let Some(qro_obj) = args.get("qrOverlay").and_then(|v| v.as_object()) {
        if let Some(content) = qro_obj.get("content").and_then(|v| v.as_str()) {
            let qro = wandel_core::QrOverlaySettings {
                content: content.to_string(),
                position: parse_watermark_pos(qro_obj.get("position").and_then(|v| v.as_str())),
                scale_percent: qro_obj
                    .get("scalePercent")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(16.0) as f32,
                margin_px: qro_obj
                    .get("marginPx")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(24) as u32,
                dark_hex: qro_obj
                    .get("darkHex")
                    .and_then(|v| v.as_str())
                    .unwrap_or("#111827")
                    .to_string(),
                light_hex: qro_obj
                    .get("lightHex")
                    .and_then(|v| v.as_str())
                    .unwrap_or("#ffffff")
                    .to_string(),
                frame_label: qro_obj
                    .get("frameLabel")
                    .and_then(|v| v.as_str())
                    .map(String::from),
            };
            settings.image.qr_overlay = Some(qro.clone());
            settings.video.qr_overlay = Some(qro);
        }
    }
    if let Some(ld) = args.get("lensDistortion").and_then(|v| v.as_f64()) {
        settings.image.lens_distortion = (ld as f32).clamp(-1.0, 1.0);
    }
    if let Some(rp) = args.get("reflectionPercent").and_then(|v| v.as_u64()) {
        settings.image.reflection_percent = (rp as u8).min(50);
    }
    if let Some(bs) = args.get("bloomStrength").and_then(|v| v.as_f64()) {
        settings.image.bloom_strength = (bs as f32).clamp(0.0, 1.0);
    }
    if let Some(ms) = args.get("mistStrength").and_then(|v| v.as_f64()) {
        settings.image.mist_strength = (ms as f32).clamp(0.0, 1.0);
    }
    if let Some(de) = args.get("detailEnhance").and_then(|v| v.as_f64()) {
        settings.image.detail_enhance = (de as f32).clamp(0.0, 1.0);
    }
    if let Some(pt) = args.get("perspectiveTilt").and_then(|v| v.as_f64()) {
        settings.image.perspective_tilt = (pt as f32).clamp(-1.0, 1.0);
    }
    if let Some(aw) = args
        .get("audioWaveHex")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        settings.video.audio_wave_hex = Some(aw.trim().to_string());
    }
    if let Some(pb) = args.get("padBlur").and_then(|v| v.as_bool()) {
        settings.image.pad_blur = pb;
    }
    if let Some(lt_obj) = args.get("lowerThird").and_then(|v| v.as_object()) {
        if let Some(title) = lt_obj
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            settings.video.lower_third = Some(wandel_core::LowerThirdSettings {
                title: title.to_string(),
                subtitle: lt_obj
                    .get("subtitle")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from),
                accent_hex: lt_obj
                    .get("accentHex")
                    .and_then(|v| v.as_str())
                    .unwrap_or("#6366f1")
                    .to_string(),
                start_secs: lt_obj
                    .get("startSecs")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.5) as f32,
                duration_secs: lt_obj
                    .get("durationSecs")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(5.0) as f32,
            });
        }
    }
    if let Some(cc) = args.get("customCrop").and_then(|v| v.as_object()) {
        if let (Some(x), Some(y), Some(w), Some(h)) = (
            cc.get("x").and_then(|v| v.as_f64()),
            cc.get("y").and_then(|v| v.as_f64()),
            cc.get("width").and_then(|v| v.as_f64()),
            cc.get("height").and_then(|v| v.as_f64()),
        ) {
            settings.image.custom_crop = Some(wandel_core::NormalizedCrop {
                x: (x as f32).clamp(0.0, 0.95),
                y: (y as f32).clamp(0.0, 0.95),
                width: (w as f32).clamp(0.05, 1.0),
                height: (h as f32).clamp(0.05, 1.0),
            });
        }
    }
    if let Some(st) = args.get("splitTone").and_then(|v| v.as_object()) {
        if let (Some(sh), Some(hi)) = (
            st.get("shadowHex").and_then(|v| v.as_str()),
            st.get("highlightHex").and_then(|v| v.as_str()),
        ) {
            let strength = st.get("strength").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
            settings.image.split_tone =
                Some((sh.to_string(), hi.to_string(), strength.clamp(0.0, 1.0)));
        }
    }
    if let Some(bg) = str_arg(args, "backgroundHex") {
        settings.image.background_hex = Some(bg.to_string());
    }
    if let Some(wm_val) = args.get("watermark") {
        match parse_logo_watermark(ctx, wm_val) {
            Ok(wm) => settings.image.watermark = wm,
            Err(e) => return ToolCallOutcome::err(e),
        }
    }
    if let Some(flt) = str_arg(args, "filter") {
        settings.image.filter_preset = match ImageFilterPreset::from_name(flt) {
            Some(p) => p,
            None => return ToolCallOutcome::err(format!("Unknown filter '{}'", flt)),
        };
    }
    if let Some(fi) = args.get("filterIntensity").and_then(|v| v.as_f64()) {
        settings.image.filter_intensity = (fi as f32).clamp(0.0, 1.0);
    }
    if let Some(pad) = args.get("framePaddingPx").and_then(|v| v.as_u64()) {
        settings.image.frame_padding_px = pad as u32;
    }
    if let Some(g) = str_arg(args, "frameGradient") {
        settings.image.frame_gradient = match g {
            "none" => FrameGradient::None,
            "indigo" => FrameGradient::Indigo,
            "sunset" => FrameGradient::Sunset,
            "ocean" => FrameGradient::Ocean,
            "emerald" => FrameGradient::Emerald,
            "midnight" => FrameGradient::Midnight,
            other => return ToolCallOutcome::err(format!("Unknown frameGradient '{}'", other)),
        };
    }
    if let Some(fs) = str_arg(args, "frameStyle") {
        settings.image.frame_style = match fs {
            "plain" => wandel_core::FrameStyle::Plain,
            "browser_light" => wandel_core::FrameStyle::BrowserLight,
            "browser_dark" => wandel_core::FrameStyle::BrowserDark,
            "polaroid" => wandel_core::FrameStyle::Polaroid,
            "film_strip" | "filmstrip" | "35mm" => wandel_core::FrameStyle::FilmStrip,
            other => return ToolCallOutcome::err(format!("Unknown frameStyle '{}'", other)),
        };
    }
    if let Some(v) = args.get("dropShadow").and_then(|v| v.as_bool()) {
        settings.image.drop_shadow = v;
    }
    if let Some(v) = args.get("mute").and_then(|v| v.as_bool()) {
        settings.video.mute_audio = v;
    }
    if let Some(fps) = args.get("fps").and_then(|v| v.as_u64()) {
        settings.video.max_fps = Some(fps as u8);
    }
    if let Some(gfps) = args.get("gifFps").and_then(|v| v.as_u64()) {
        settings.video.gif_fps = (gfps as u8).clamp(1, 30);
    }
    if let Some(ab) = args.get("audioBitrateKbps").and_then(|v| v.as_u64()) {
        settings.video.audio_bitrate_kbps = (ab as u16).clamp(32, 512);
    }
    if let Some(sr) = args.get("sampleRateHz").and_then(|v| v.as_u64()) {
        settings.video.sample_rate_hz = Some(sr as u32);
    }
    if let Some(m) = args.get("mono").and_then(|v| v.as_bool()) {
        settings.video.mono = m;
    }
    if let Some(sub) = str_arg(args, "subtitlePath") {
        let p = PathBuf::from(sub);
        if let Err(e) = ctx.validate_path(&p) {
            return ToolCallOutcome::err(e);
        }
        settings.video.subtitle_path = Some(p);
    }
    if let Some(pos) = str_arg(args, "subtitlePosition") {
        settings.video.subtitle_position = match pos {
            "social_safe" => wandel_core::SubtitlePosition::SocialSafe,
            "bottom" => wandel_core::SubtitlePosition::Bottom,
            "center" => wandel_core::SubtitlePosition::Center,
            "top" => wandel_core::SubtitlePosition::Top,
            other => {
                return ToolCallOutcome::err(format!("Unknown subtitlePosition '{}'", other));
            }
        };
    }
    if let Some(style) = str_arg(args, "subtitleStyle") {
        settings.video.subtitle_style = match style {
            "viral_pill" => wandel_core::SubtitleStyle::ViralPill,
            "bold_yellow" => wandel_core::SubtitleStyle::BoldYellow,
            "clean_outline" => wandel_core::SubtitleStyle::CleanOutline,
            "minimal" => wandel_core::SubtitleStyle::Minimal,
            other => {
                return ToolCallOutcome::err(format!("Unknown subtitleStyle '{}'", other));
            }
        };
    }
    if let Some(sz) = args.get("subtitleSizePercent").and_then(|v| v.as_f64()) {
        settings.video.subtitle_size_percent = (sz as f32).clamp(2.0, 10.0);
    }
    if let Some(off) = args.get("subtitleOffsetSecs").and_then(|v| v.as_f64()) {
        settings.video.subtitle_offset_secs = (off as f32).clamp(-60.0, 60.0);
    }
    if let Some(soft) = args.get("subtitleSoftMux").and_then(|v| v.as_bool()) {
        settings.video.subtitle_soft_mux = soft;
    }
    if let Some(ra) = str_arg(args, "replaceAudioPath") {
        let p = PathBuf::from(ra);
        if let Err(e) = ctx.validate_path(&p) {
            return ToolCallOutcome::err(e);
        }
        settings.video.replace_audio_path = Some(p);
    }
    if let Some(mv) = args.get("mixAudioVolume").and_then(|v| v.as_f64()) {
        settings.video.mix_audio_volume = Some((mv as f32).clamp(0.05, 1.0));
    }
    if let Some(lut) = str_arg(args, "lutPath") {
        let p = PathBuf::from(lut);
        if let Err(e) = ctx.validate_path(&p) {
            return ToolCallOutcome::err(e);
        }
        settings.image.lut_path = Some(p.clone());
        settings.video.lut_path = Some(p);
    }
    if let Some(vf) = str_arg(args, "videoFilter") {
        settings.video.color_filter = match vf {
            "none" => wandel_core::VideoColorFilter::None,
            "cinematic" => wandel_core::VideoColorFilter::Cinematic,
            "vintage" => wandel_core::VideoColorFilter::Vintage,
            "vivid" => wandel_core::VideoColorFilter::Vivid,
            "warm" => wandel_core::VideoColorFilter::Warm,
            "cool" => wandel_core::VideoColorFilter::Cool,
            "bw_tonal" | "bw" => wandel_core::VideoColorFilter::BwTonal,
            "super8" => wandel_core::VideoColorFilter::Super8,
            other => return ToolCallOutcome::err(format!("Unknown videoFilter '{}'", other)),
        };
    }
    settings.video.fade_in_secs = args
        .get("fadeInSecs")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32);
    settings.video.fade_out_secs = args
        .get("fadeOutSecs")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32);
    if let Some(vwm_val) = args.get("videoWatermark") {
        match parse_logo_watermark(ctx, vwm_val) {
            Ok(wm) => settings.video.watermark = wm,
            Err(e) => return ToolCallOutcome::err(e),
        }
    }
    if let Some(vtwm) = args.get("videoTextWatermark").and_then(|v| v.as_object()) {
        if let Some(text) = vtwm.get("text").and_then(|v| v.as_str()) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let pos = parse_watermark_pos(vtwm.get("position").and_then(|v| v.as_str()));
                settings.video.text_watermark = Some(TextWatermarkSettings {
                    text: trimmed.to_string(),
                    font_size_percent: vtwm
                        .get("fontSizePercent")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(4.5) as f32,
                    color: vtwm
                        .get("color")
                        .and_then(|v| v.as_str())
                        .unwrap_or("#ffffff")
                        .to_string(),
                    opacity: vtwm.get("opacity").and_then(|v| v.as_f64()).unwrap_or(0.85) as f32,
                    margin_px: vtwm.get("marginPx").and_then(|v| v.as_u64()).unwrap_or(24) as u32,
                    position: pos,
                    tiled: vtwm.get("tiled").and_then(|v| v.as_bool()).unwrap_or(false),
                    custom_x: vtwm
                        .get("customX")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32),
                    custom_y: vtwm
                        .get("customY")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32),
                });
            }
        }
    }
    settings.video.watermark_start_secs = args.get("watermarkStartSecs").and_then(|v| v.as_f64());
    settings.video.watermark_end_secs = args.get("watermarkEndSecs").and_then(|v| v.as_f64());
    settings.video.trim_start_secs = args.get("trimStart").and_then(|v| v.as_f64());
    settings.video.trim_end_secs = args.get("trimEnd").and_then(|v| v.as_f64());
    if let Some(sp) = args.get("speed").and_then(|v| v.as_f64()) {
        settings.video.speed = sp as f32;
    }
    if let Some(db) = args.get("gainDb").and_then(|v| v.as_f64()) {
        settings.video.audio_gain_db = db as f32;
    }
    if let Some(rf) = str_arg(args, "videoReframe") {
        settings.video.aspect_reframe = match rf {
            "none" => VideoAspectReframe::None,
            "9:16" => VideoAspectReframe::Portrait9x16,
            "4:5" => VideoAspectReframe::Portrait4x5,
            "1:1" => VideoAspectReframe::Square1x1,
            "16:9" => VideoAspectReframe::Landscape16x9,
            other => return ToolCallOutcome::err(format!("Unknown videoReframe '{}'", other)),
        };
    }
    if let Some(pm) = str_arg(args, "playbackMode") {
        settings.video.playback_mode = match pm {
            "normal" => VideoPlaybackMode::Normal,
            "reverse" => VideoPlaybackMode::Reverse,
            "boomerang" => VideoPlaybackMode::Boomerang,
            other => return ToolCallOutcome::err(format!("Unknown playbackMode '{}'", other)),
        };
    }
    if let Some(v) = args.get("remux").and_then(|v| v.as_bool()) {
        settings.video.remux_only = v;
    }
    if let Some(v) = args.get("denoiseAudio").and_then(|v| v.as_bool()) {
        settings.video.denoise_audio = v;
    }
    if let Some(v) = args.get("stabilize").and_then(|v| v.as_bool()) {
        settings.video.stabilize = v;
    }
    if let Some(v) = args.get("reframeCrop").and_then(|v| v.as_bool()) {
        settings.video.reframe_crop = v;
    }
    if let Some(v) = args.get("videoFade").and_then(|v| v.as_bool()) {
        settings.video.video_fade = v;
    }
    if let Some(v) = args.get("autoCropBlack").and_then(|v| v.as_bool()) {
        settings.video.auto_crop_black = v;
    }
    if let Some(st) = args.get("audioPitchSemitones").and_then(|v| v.as_f64()) {
        settings.video.audio_pitch_semitones = (st as f32).clamp(-12.0, 12.0);
    }
    if let Some(v) = args.get("videoVignette").and_then(|v| v.as_bool()) {
        settings.video.video_vignette = v;
    }
    if let Some(v) = args.get("flipV").and_then(|v| v.as_bool()) {
        settings.video.flip_vertical = v;
    }
    if let Some(cap) = str_arg(args, "videoCaption") {
        let trimmed = cap.trim();
        if !trimmed.is_empty() {
            settings.video.caption_text = Some(trimmed.to_string());
        }
    }
    if let Some(vb) = args.get("videoBrightness").and_then(|v| v.as_f64()) {
        settings.video.brightness = (vb as f32).clamp(-1.0, 1.0);
    }
    if let Some(vc) = args.get("videoContrast").and_then(|v| v.as_f64()) {
        settings.video.contrast = (vc as f32).clamp(0.2, 2.0);
    }
    if let Some(vs) = args.get("videoSaturation").and_then(|v| v.as_f64()) {
        settings.video.saturation = (vs as f32).clamp(0.0, 3.0);
    }
    if let Some(v) = args.get("audioCompress").and_then(|v| v.as_bool()) {
        settings.video.audio_compress = v;
    }
    if let Some(v) = args.get("videoGrayscale").and_then(|v| v.as_bool()) {
        settings.video.video_grayscale = v;
    }
    if let Some(vb) = args.get("videoBlur").and_then(|v| v.as_f64()) {
        settings.video.video_blur = (vb as f32).clamp(0.0, 20.0);
    }
    if let Some(lc) = args.get("loopCount").and_then(|v| v.as_u64()) {
        settings.video.loop_count = (lc as u32).clamp(1, 10);
    }
    if let Some(vg) = args.get("videoGrain").and_then(|v| v.as_f64()) {
        settings.video.video_grain = (vg as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = args.get("audioHighpass").and_then(|v| v.as_bool()) {
        settings.video.audio_highpass = v;
    }
    if let Some(v) = args.get("videoDenoise").and_then(|v| v.as_bool()) {
        settings.video.video_denoise = v;
    }
    if let Some(v) = args.get("cinemaBars").and_then(|v| v.as_bool()) {
        settings.video.cinema_bars = v;
    }
    if let Some(v) = args.get("audioStereoWiden").and_then(|v| v.as_bool()) {
        settings.video.audio_stereo_widen = v;
    }
    if let Some(vg) = args.get("videoGamma").and_then(|v| v.as_f64()) {
        settings.video.video_gamma = (vg as f32).clamp(0.2, 3.0);
    }
    if let Some(v) = args.get("videoDeflicker").and_then(|v| v.as_bool()) {
        settings.video.video_deflicker = v;
    }
    if let Some(v) = args.get("audioLimiter").and_then(|v| v.as_bool()) {
        settings.video.audio_limiter = v;
    }
    if let Some(vt) = args.get("videoTemperature").and_then(|v| v.as_f64()) {
        settings.video.video_temperature = (vt as f32).clamp(-1.0, 1.0);
    }
    if let Some(vp) = args.get("videoPixelate").and_then(|v| v.as_u64()) {
        settings.video.video_pixelate = (vp as u32).min(48);
    }
    if let Some(v) = args.get("audioReverb").and_then(|v| v.as_bool()) {
        settings.video.audio_reverb = v;
    }
    if let Some(v) = args.get("audioGate").and_then(|v| v.as_bool()) {
        settings.video.audio_gate = v;
    }
    if let Some(v) = args.get("videoNegate").and_then(|v| v.as_bool()) {
        settings.video.video_negate = v;
    }
    if let Some(v) = args.get("videoEdgeDetect").and_then(|v| v.as_bool()) {
        settings.video.video_edge_detect = v;
    }
    if let Some(h) = args.get("videoHueDeg").and_then(|v| v.as_f64()) {
        settings.video.video_hue_deg = (h as f32).clamp(-180.0, 180.0);
    }
    if let Some(v) = args.get("videoMotionBlur").and_then(|v| v.as_bool()) {
        settings.video.video_motion_blur = v;
    }
    if let Some(v) = args.get("audioChorus").and_then(|v| v.as_bool()) {
        settings.video.audio_chorus = v;
    }
    if let Some(rs) = args.get("videoRgbShift").and_then(|v| v.as_u64()) {
        settings.video.video_rgb_shift = (rs as u32).clamp(0, 16);
    }
    if let Some(v) = args.get("videoNoir").and_then(|v| v.as_bool()) {
        settings.video.video_noir = v;
    }
    if let Some(v) = args.get("audioMuffle").and_then(|v| v.as_bool()) {
        settings.video.audio_muffle = v;
    }
    if let Some(v) = args.get("subtitleKaraoke").and_then(|v| v.as_bool()) {
        settings.video.subtitle_karaoke = v;
    }
    if let Some(acc) = str_arg(args, "subtitleAccentHex") {
        settings.video.subtitle_accent_hex = acc.to_string();
    }
    if let Some(pb) = str_arg(args, "progressBarHex") {
        settings.video.progress_bar_hex = Some(pb.to_string());
    }
    if let Some(vc) = args.get("videoCrop").and_then(|v| v.as_object()) {
        if let (Some(x), Some(y), Some(w), Some(h)) = (
            vc.get("x").and_then(|v| v.as_f64()),
            vc.get("y").and_then(|v| v.as_f64()),
            vc.get("width").and_then(|v| v.as_f64()),
            vc.get("height").and_then(|v| v.as_f64()),
        ) {
            settings.video.custom_crop = Some(wandel_core::NormalizedCrop {
                x: (x as f32).clamp(0.0, 0.95),
                y: (y as f32).clamp(0.0, 0.95),
                width: (w as f32).clamp(0.05, 1.0),
                height: (h as f32).clamp(0.05, 1.0),
            });
        }
    }
    if let Some(eq) = str_arg(args, "audioEq") {
        settings.video.audio_eq = match eq {
            "none" => wandel_core::AudioEqPreset::None,
            "podcast" => wandel_core::AudioEqPreset::Podcast,
            "bass_boost" | "bass" => wandel_core::AudioEqPreset::BassBoost,
            "treble_boost" | "treble" => wandel_core::AudioEqPreset::TrebleBoost,
            "telephone" | "phone" => wandel_core::AudioEqPreset::Telephone,
            other => return ToolCallOutcome::err(format!("Unknown audioEq '{}'", other)),
        };
    }
    if let Some(v) = args.get("normalizeAudio").and_then(|v| v.as_bool()) {
        settings.video.normalize_loudness = v;
    }
    if let Some(v) = args.get("trimSilence").and_then(|v| v.as_bool()) {
        settings.video.trim_silence = v;
    }
    if let Some(v) = args.get("deinterlace").and_then(|v| v.as_bool()) {
        settings.video.deinterlace = v;
    }
    if let Some(v) = args.get("videoSharpen").and_then(|v| v.as_bool()) {
        settings.video.video_sharpen = v;
    }
    if let Some(twm_text) = str_arg(args, "textWatermark") {
        settings.image.text_watermark = Some(TextWatermarkSettings {
            text: twm_text.to_string(),
            font_size_percent: args
                .get("textWatermarkSizePercent")
                .and_then(|v| v.as_f64())
                .unwrap_or(4.5) as f32,
            color: str_arg(args, "textWatermarkColor")
                .unwrap_or("#ffffff")
                .to_string(),
            opacity: args
                .get("textWatermarkOpacity")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.75) as f32,
            margin_px: args
                .get("textWatermarkMarginPx")
                .and_then(|v| v.as_u64())
                .unwrap_or(24) as u32,
            position: parse_watermark_pos(str_arg(args, "textWatermarkPosition")),
            tiled: args
                .get("tiledWatermark")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            custom_x: args
                .get("textWatermarkX")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32),
            custom_y: args
                .get("textWatermarkY")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32),
        });
    }
    if let Some(dpi) = args.get("pdfDpi").and_then(|v| v.as_u64()) {
        settings.pdf.dpi = (dpi as u16).clamp(72, 300);
    }
    if let Some(pr) = str_arg(args, "pdfPageRange") {
        settings.pdf.page_range = pr.to_string();
    }
    if let Some(bg_col) = str_arg(args, "removeBgColor") {
        if !bg_col.trim().is_empty() {
            settings.image.remove_bg_color = Some(bg_col.trim().to_string());
        }
    }
    if let Some(tol) = args.get("removeBgTolerance").and_then(|v| v.as_u64()) {
        settings.image.remove_bg_tolerance = tol.min(120) as u8;
    }
    if let Some(bg_img) = str_arg(args, "replaceBgImage") {
        if !bg_img.trim().is_empty() {
            let p = PathBuf::from(bg_img.trim());
            if let Err(e) = ctx.validate_path(&p) {
                return ToolCallOutcome::err(e);
            }
            settings.image.replace_bg_image = Some(p);
        }
    }
    if let Some(cap) = str_arg(args, "caption") {
        if !cap.trim().is_empty() {
            settings.image.caption_text = Some(cap.trim().to_string());
        }
    }
    if let Some(duo) = args.get("duotone").and_then(|v| v.as_array()) {
        if duo.len() == 2 {
            if let (Some(d), Some(l)) = (duo[0].as_str(), duo[1].as_str()) {
                settings.image.duotone = Some((d.trim().to_string(), l.trim().to_string()));
            }
        }
    }
    if let Some(also) = args.get("alsoFormats").and_then(|v| v.as_array()) {
        for v in also {
            if let Some(s) = v.as_str() {
                if let Some(fmt) = ImageFormat::from_extension(&s.trim().to_ascii_lowercase()) {
                    if fmt.can_encode() && !settings.image.extra_formats.contains(&fmt) {
                        settings.image.extra_formats.push(fmt);
                    }
                }
            }
        }
    }
    if let Some(regions) = args.get("blurRegions").and_then(|v| v.as_array()) {
        for r in regions {
            if let (Some(x), Some(y), Some(width), Some(height)) = (
                r.get("x").and_then(|v| v.as_f64()),
                r.get("y").and_then(|v| v.as_f64()),
                r.get("width").and_then(|v| v.as_f64()),
                r.get("height").and_then(|v| v.as_f64()),
            ) {
                settings
                    .image
                    .blur_regions
                    .push(wandel_core::NormalizedCrop {
                        x: x as f32,
                        y: y as f32,
                        width: width as f32,
                        height: height as f32,
                    });
            }
        }
    }

    settings.output = OutputSettings {
        output_dir: str_arg(args, "outputDir").map(PathBuf::from),
        suffix: str_arg(args, "suffix").unwrap_or("").to_string(),
        rename_template: str_arg(args, "namingTemplate").unwrap_or("").to_string(),
        preserve_folder_structure: args
            .get("preserveStructure")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        overwrite: args
            .get("overwrite")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        bundle_zip: args
            .get("bundleZip")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        trash_originals: args
            .get("trashOriginals")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    };

    let inspected = inspect_paths(
        &inputs,
        ctx.ffmpeg_path.as_deref(),
        ctx.ffprobe_path.as_deref(),
    );
    if inspected.is_empty() {
        return ToolCallOutcome::err("No supported media files found in 'inputs'");
    }

    let dry_run = args
        .get("dryRun")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if dry_run {
        let planned: Vec<Value> = inspected
            .iter()
            .map(|m| {
                let ext = match m.media_kind {
                    MediaKind::Image | MediaKind::Pdf => settings.image.format.extension(),
                    MediaKind::Video | MediaKind::Audio => settings.video.target.extension(),
                };
                let src = PathBuf::from(&m.path);
                let out_dir = settings
                    .output
                    .output_dir
                    .clone()
                    .unwrap_or_else(|| src.parent().unwrap_or(Path::new(".")).to_path_buf());
                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
                let planned_path =
                    out_dir.join(format!("{}{}.{}", stem, settings.output.suffix, ext));
                json!({
                    "inputPath": m.path,
                    "mediaKind": m.media_kind,
                    "inputBytes": m.size_bytes,
                    "plannedOutputPath": planned_path.to_string_lossy()
                })
            })
            .collect();
        return ToolCallOutcome::ok(json!({
            "dryRun": true,
            "count": planned.len(),
            "planned": planned
        }));
    }

    let total = inspected.len() as f64;
    let input_sizes: std::collections::HashMap<String, u64> = inspected
        .iter()
        .map(|m| (m.id.clone(), m.size_bytes))
        .collect();

    let jobs: Vec<JobItem> = inspected
        .into_iter()
        .map(|m| JobItem {
            id: m.id,
            path: PathBuf::from(m.path),
            media_kind: m.media_kind,
            duration_secs: m.duration_secs,
            width: m.width,
            height: m.height,
            relative_dir: m.relative_dir,
            image_override: None,
            video_override: None,
        })
        .collect();

    let completed_items = Arc::new(Mutex::new(Vec::<Value>::new()));
    let failed_items = Arc::new(Mutex::new(Vec::<Value>::new()));
    let summary = Arc::new(Mutex::new(json!({})));
    let done_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let comp_ref = Arc::clone(&completed_items);
    let fail_ref = Arc::clone(&failed_items);
    let sum_ref = Arc::clone(&summary);
    let done_ref = Arc::clone(&done_counter);

    run_batch(
        jobs,
        &settings,
        &ctx.hardware,
        ctx.ffmpeg_path.as_deref(),
        cancel,
        move |ev| match ev {
            ProgressEvent::FileCompleted {
                id,
                output_path,
                output_bytes,
                duration_ms,
            } => {
                let in_bytes = input_sizes.get(&id).copied().unwrap_or(0);
                let saved_pct = if in_bytes > 0 {
                    ((1.0 - (output_bytes as f64 / in_bytes as f64)) * 100.0).round() as i64
                } else {
                    0
                };
                if let Ok(mut guard) = comp_ref.lock() {
                    guard.push(json!({
                        "inputPath": id,
                        "outputPath": output_path,
                        "inputBytes": in_bytes,
                        "outputBytes": output_bytes,
                        "savedPercent": saved_pct,
                        "durationMs": duration_ms
                    }));
                }
                let n = done_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                on_progress(n as f64, total, "Converted file");
            }
            ProgressEvent::FileFailed { id, error } => {
                if let Ok(mut guard) = fail_ref.lock() {
                    guard.push(json!({ "inputPath": id, "error": error }));
                }
                let n = done_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                on_progress(n as f64, total, "File failed");
            }
            ProgressEvent::BatchFinished {
                completed,
                failed,
                cancelled,
                total_duration_ms,
            } => {
                if let Ok(mut guard) = sum_ref.lock() {
                    *guard = json!({
                        "completed": completed,
                        "failed": failed,
                        "cancelled": cancelled,
                        "totalDurationMs": total_duration_ms
                    });
                }
            }
            _ => {}
        },
    );

    let mut comp = completed_items
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let fail = failed_items.lock().map(|g| g.clone()).unwrap_or_default();
    let sum = summary
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| json!({}));

    if return_base64 {
        use base64::Engine as _;
        for item in &mut comp {
            if let Some(out_path) = item
                .get("outputPath")
                .and_then(|v| v.as_str())
                .map(String::from)
            {
                if let Ok(bytes) = std::fs::read(&out_path) {
                    let ext = Path::new(&out_path)
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("bin");
                    let mime = mime_for_ext(ext);
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    let data_url = format!("data:{};base64,{}", mime, b64);
                    if let Some(obj) = item.as_object_mut() {
                        obj.insert("mimeType".into(), json!(mime));
                        obj.insert("base64".into(), json!(b64));
                        obj.insert("dataUrl".into(), json!(data_url));
                    }
                }
            }
        }
    }

    if let Some(dir) = inline_temp_dir {
        let _ = std::fs::remove_dir_all(dir);
    }

    let is_error = comp.is_empty() && !fail.is_empty();
    ToolCallOutcome {
        payload: json!({
            "summary": sum,
            "completed": comp,
            "failed": fail
        }),
        is_error,
    }
}

fn tool_pdf_ops(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("Missing required 'action'");
    };
    if let Some(inp) = str_arg(args, "input") {
        if let Err(e) = ctx.validate_path(Path::new(inp)) {
            return ToolCallOutcome::err(e);
        }
    }
    if let Err(e) = ctx.validate_paths(&path_list_arg(args, "inputs")) {
        return ToolCallOutcome::err(e);
    }

    if action == "search" {
        let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
            return ToolCallOutcome::err("'input' is required for search");
        };
        let Some(query) = str_arg(args, "text") else {
            return ToolCallOutcome::err("'text' query is required for search");
        };
        let case_sensitive = args
            .get("caseSensitive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        return match wandel_core::search_pdf_text(&input, query, case_sensitive) {
            Ok(matches) => ToolCallOutcome::ok(json!({
                "query": query,
                "matchPages": matches.len(),
                "matches": matches
            })),
            Err(e) => ToolCallOutcome::err(e.to_string()),
        };
    }

    if action == "split_odd_even" {
        let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
            return ToolCallOutcome::err("'input' is required for split_odd_even");
        };
        let Some(odd_str) = str_arg(args, "oddOutput") else {
            return ToolCallOutcome::err("'oddOutput' is required for split_odd_even");
        };
        let Some(even_str) = str_arg(args, "evenOutput") else {
            return ToolCallOutcome::err("'evenOutput' is required for split_odd_even");
        };
        let odd_out = PathBuf::from(odd_str);
        let even_out = PathBuf::from(even_str);
        if let Err(e) = ctx.validate_path(&odd_out) {
            return ToolCallOutcome::err(e);
        }
        if let Err(e) = ctx.validate_path(&even_out) {
            return ToolCallOutcome::err(e);
        }
        return match wandel_core::split_pdf_odd_even(&input, &odd_out, &even_out) {
            Ok((odd_pages, even_pages, odd_bytes, even_bytes)) => ToolCallOutcome::ok(json!({
                "oddOutput": odd_str,
                "evenOutput": even_str,
                "oddPages": odd_pages,
                "evenPages": even_pages,
                "oddBytes": odd_bytes,
                "evenBytes": even_bytes
            })),
            Err(e) => ToolCallOutcome::err(e.to_string()),
        };
    }

    if action == "extract_bookmarks" {
        let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
            return ToolCallOutcome::err("'input' is required for extract_bookmarks");
        };
        if let Err(e) = ctx.validate_path(&input) {
            return ToolCallOutcome::err(e);
        }
        return match wandel_core::extract_pdf_bookmarks(&input) {
            Ok(bms) => {
                ToolCallOutcome::ok(json!({ "input": input, "count": bms.len(), "bookmarks": bms }))
            }
            Err(e) => ToolCallOutcome::err(e.to_string()),
        };
    }

    let Some(output_str) = str_arg(args, "output") else {
        return ToolCallOutcome::err("Missing required 'output' path");
    };
    let output = PathBuf::from(output_str);
    if let Err(e) = ctx.validate_path(&output) {
        return ToolCallOutcome::err(e);
    }

    let res: Result<Value, String> = match action {
        "merge_images" => {
            let inputs = path_list_arg(args, "inputs");
            let fit = match str_arg(args, "pageFit").unwrap_or("fit") {
                "a4" => PdfPageFit::A4,
                "letter" => PdfPageFit::Letter,
                _ => PdfPageFit::FitToImage,
            };
            merge_images_to_pdf(
                &inputs,
                &output,
                &ImageSettings::default(),
                fit,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|bytes| json!({ "output": output_str, "bytes": bytes, "pages": inputs.len() }))
            .map_err(|e| e.to_string())
        }
        "concat" => {
            let inputs = path_list_arg(args, "inputs");
            merge_pdfs(&inputs, &output)
                .map(
                    |bytes| json!({ "output": output_str, "bytes": bytes, "inputs": inputs.len() }),
                )
                .map_err(|e| e.to_string())
        }
        "split" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for split");
            };
            let pages = str_arg(args, "pages").unwrap_or("1");
            split_pdf(&input, pages, &output)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "pages": pages }))
                .map_err(|e| e.to_string())
        }
        "compress" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for compress");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(120) as u16;
            let q = args.get("quality").and_then(|v| v.as_u64()).unwrap_or(70) as u8;
            compress_pdf(&input, &output, dpi, q)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "dpi": dpi, "quality": q }))
                .map_err(|e| e.to_string())
        }
        "rotate" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for rotate");
            };
            let deg = args.get("degrees").and_then(|v| v.as_u64()).unwrap_or(90) as u16;
            let pages = str_arg(args, "pages");
            rotate_pdf_pages(&input, &output, deg, pages)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "degrees": deg }))
                .map_err(|e| e.to_string())
        }
        "reorder" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for reorder");
            };
            let Some(pages) = str_arg(args, "pages") else {
                return ToolCallOutcome::err("'pages' spec (e.g. '3,1-2') is required for reorder");
            };
            reorder_pdf_pages(&input, &output, pages)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "pages": pages }))
                .map_err(|e| e.to_string())
        }
        "stamp" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for stamp");
            };
            let text = str_arg(args, "text").unwrap_or("CONFIDENTIAL");
            stamp_pdf_text(&input, &output, text)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "text": text }))
                .map_err(|e| e.to_string())
        }
        "number" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for number");
            };
            let fmt = str_arg(args, "text").unwrap_or("{n} / {total}");
            number_pdf_pages(&input, &output, fmt)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "format": fmt }))
                .map_err(|e| e.to_string())
        }
        "extract_images" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for extract_images");
            };
            extract_pdf_images(&input, &output)
                .map(|files| json!({ "outputDir": output_str, "count": files.len(), "files": files }))
                .map_err(|e| e.to_string())
        }
        "scrub_metadata" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for scrub_metadata");
            };
            scrub_pdf_metadata(&input, &output)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "extract_text" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for extract_text");
            };
            wandel_core::export_pdf_text_file(&input, &output)
                .map(|(pages, bytes)| json!({ "output": output_str, "pages": pages, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "dark_mode" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for dark_mode");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            wandel_core::convert_pdf_dark_mode(&input, &output, dpi)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "dpi": dpi }))
                .map_err(|e| e.to_string())
        }
        "extract_markdown" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for extract_markdown");
            };
            wandel_core::export_pdf_markdown_file(&input, &output)
                .map(|(pages, bytes)| json!({ "output": output_str, "pages": pages, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "two_up" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for two_up");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            wandel_core::convert_pdf_two_up(&input, &output, dpi)
                .map(|(sheets, bytes)| json!({ "output": output_str, "sheets": sheets, "bytes": bytes, "dpi": dpi }))
                .map_err(|e| e.to_string())
        }
        "four_up" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for four_up");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            wandel_core::convert_pdf_four_up(&input, &output, dpi)
                .map(|(sheets, bytes)| json!({ "output": output_str, "sheets": sheets, "bytes": bytes, "dpi": dpi }))
                .map_err(|e| e.to_string())
        }
        "set_metadata" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for set_metadata");
            };
            wandel_core::set_pdf_metadata(
                &input,
                &output,
                str_arg(args, "title").or_else(|| str_arg(args, "text")),
                str_arg(args, "author"),
                str_arg(args, "subject"),
                str_arg(args, "keywords"),
            )
            .map(|bytes| json!({ "output": output_str, "bytes": bytes }))
            .map_err(|e| e.to_string())
        }
        "organize" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for organize");
            };
            let Some(plan_arr) = args.get("plan").and_then(|v| v.as_array()) else {
                return ToolCallOutcome::err(
                    "'plan' array of {sourcePage, rotate} is required for organize",
                );
            };
            let mut plan = Vec::with_capacity(plan_arr.len());
            for item in plan_arr {
                let Some(sp) = item.get("sourcePage").and_then(|v| v.as_u64()) else {
                    return ToolCallOutcome::err(
                        "Each plan item requires integer 'sourcePage' >= 1",
                    );
                };
                let rot = item.get("rotate").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                plan.push(wandel_core::PdfPagePlan {
                    page: sp as usize,
                    rotation_delta: rot,
                });
            }
            wandel_core::organize_pdf_pages(&input, &output, &plan)
                .map(|bytes| json!({ "output": output_str, "pages": plan.len(), "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "remove_blank_pages" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for remove_blank_pages");
            };
            let thresh = args
                .get("threshold")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.995) as f32;
            wandel_core::remove_blank_pdf_pages(&input, &output, thresh)
                .map(|(kept, removed, bytes)| {
                    json!({ "output": output_str, "keptPages": kept, "removedPages": removed, "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "interleave" => {
            let inputs = path_list_arg(args, "inputs");
            if inputs.len() < 2 {
                return ToolCallOutcome::err(
                    "'inputs' requires 2 PDF paths [odd, even] for interleave",
                );
            }
            let reverse_even = args
                .get("reverseEven")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            wandel_core::interleave_pdfs(&inputs[0], &inputs[1], reverse_even, &output)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "reverseEven": reverse_even })
                })
                .map_err(|e| e.to_string())
        }
        "crop_margins" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for crop_margins");
            };
            let margin_pt = args
                .get("marginPt")
                .and_then(|v| v.as_f64())
                .unwrap_or(18.0) as f32;
            wandel_core::crop_pdf_margins(&input, &output, margin_pt)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "croppedPages": pages, "bytes": bytes, "marginPt": margin_pt })
                })
                .map_err(|e| e.to_string())
        }
        "booklet" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for booklet");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            wandel_core::create_booklet_pdf(&input, &output, dpi)
                .map(|(sheets, bytes)| {
                    json!({ "output": output_str, "sheets": sheets, "bytes": bytes, "dpi": dpi })
                })
                .map_err(|e| e.to_string())
        }
        "normalize_size" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for normalize_size");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            let fit = match str_arg(args, "pageFit").unwrap_or("a4") {
                "letter" => PdfPageFit::Letter,
                _ => PdfPageFit::A4,
            };
            wandel_core::normalize_pdf_pages(&input, &output, fit, dpi)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "dpi": dpi })
                })
                .map_err(|e| e.to_string())
        }
        "poster_tile" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for poster_tile");
            };
            let cols = args.get("cols").and_then(|v| v.as_u64()).unwrap_or(2) as u32;
            let rows = args.get("rows").and_then(|v| v.as_u64()).unwrap_or(2) as u32;
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            wandel_core::tile_pdf_poster(&input, &output, cols, rows, dpi)
                .map(|(tiles, bytes)| {
                    json!({ "output": output_str, "tiles": tiles, "cols": cols, "rows": rows, "bytes": bytes, "dpi": dpi })
                })
                .map_err(|e| e.to_string())
        }
        "header_footer" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for header_footer");
            };
            let header = str_arg(args, "header");
            let footer = str_arg(args, "footer");
            wandel_core::stamp_pdf_header_footer(&input, &output, header, footer)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "grayscale" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for grayscale");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            let q = args.get("quality").and_then(|v| v.as_u64()).unwrap_or(80) as u8;
            wandel_core::convert_pdf_grayscale(&input, &output, dpi, q)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "dpi": dpi, "quality": q })
                })
                .map_err(|e| e.to_string())
        }
        "bates_number" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for bates_number");
            };
            let prefix = str_arg(args, "prefix").unwrap_or("DOC-");
            let start_num = args.get("startNum").and_then(|v| v.as_u64()).unwrap_or(1);
            let digits = args.get("digits").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
            wandel_core::bates_number_pdf(&input, &output, prefix, start_num, digits)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "prefix": prefix, "startNum": start_num })
                })
                .map_err(|e| e.to_string())
        }
        "stamp_logo" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for stamp_logo");
            };
            let Some(logo_str) = str_arg(args, "logoPath") else {
                return ToolCallOutcome::err("'logoPath' is required for stamp_logo");
            };
            let logo = PathBuf::from(logo_str);
            if let Err(e) = ctx.validate_path(&logo) {
                return ToolCallOutcome::err(e);
            }
            let scale = args
                .get("scalePercent")
                .and_then(|v| v.as_f64())
                .unwrap_or(18.0) as f32;
            let pos = match str_arg(args, "position").unwrap_or("bottom_right") {
                "top_left" => wandel_core::WatermarkPosition::TopLeft,
                "top_right" => wandel_core::WatermarkPosition::TopRight,
                "center" => wandel_core::WatermarkPosition::Center,
                "bottom_left" => wandel_core::WatermarkPosition::BottomLeft,
                _ => wandel_core::WatermarkPosition::BottomRight,
            };
            wandel_core::stamp_pdf_image(&input, &logo, &output, scale, pos)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "scalePercent": scale })
                })
                .map_err(|e| e.to_string())
        }
        "add_margins" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for add_margins");
            };
            let left = args.get("leftPt").and_then(|v| v.as_f64()).unwrap_or(36.0) as f32;
            let right = args.get("rightPt").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let top = args.get("topPt").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let bottom = args.get("bottomPt").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            wandel_core::add_pdf_margins(&input, &output, left, right, top, bottom)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "leftPt": left, "rightPt": right, "topPt": top, "bottomPt": bottom })
                })
                .map_err(|e| e.to_string())
        }
        "stamp_qr" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for stamp_qr");
            };
            let Some(text) = str_arg(args, "text") else {
                return ToolCallOutcome::err("'text' is required for stamp_qr");
            };
            let size_pt = args.get("sizePt").and_then(|v| v.as_f64()).unwrap_or(72.0) as f32;
            let pos = match str_arg(args, "position").unwrap_or("bottom_right") {
                "top_left" => wandel_core::WatermarkPosition::TopLeft,
                "top_right" => wandel_core::WatermarkPosition::TopRight,
                "center" => wandel_core::WatermarkPosition::Center,
                "bottom_left" => wandel_core::WatermarkPosition::BottomLeft,
                _ => wandel_core::WatermarkPosition::BottomRight,
            };
            wandel_core::stamp_pdf_qr(&input, &output, text, size_pt, pos)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "sizePt": size_pt })
                })
                .map_err(|e| e.to_string())
        }
        "strip_annotations" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for strip_annotations");
            };
            wandel_core::strip_pdf_annotations(&input, &output)
                .map(|(pages, removed, bytes)| {
                    json!({ "output": output_str, "pages": pages, "annotationsRemoved": removed, "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "crop_box" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for crop_box");
            };
            let Some(cb) = args.get("cropBox").and_then(|v| v.as_object()) else {
                return ToolCallOutcome::err(
                    "'cropBox' ({x, y, width, height}) is required for crop_box",
                );
            };
            let x = cb.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let y = cb.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let width = cb.get("width").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            let height = cb.get("height").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            wandel_core::crop_pdf_box(&input, &output, x, y, width, height)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "duplicate_pages" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for duplicate_pages");
            };
            let copies = args.get("copies").and_then(|v| v.as_u64()).unwrap_or(2) as usize;
            let collate = args
                .get("collate")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            wandel_core::duplicate_pdf_pages(&input, &output, copies, collate)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "copies": copies, "collate": collate })
                })
                .map_err(|e| e.to_string())
        }
        "split_chunks" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for split_chunks");
            };
            let pages_per_chunk = args
                .get("pagesPerChunk")
                .and_then(|v| v.as_u64())
                .unwrap_or(5) as usize;
            wandel_core::split_pdf_chunks(&input, &output, pages_per_chunk)
                .map(|files| {
                    let paths: Vec<String> = files
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    json!({ "outputDir": output_str, "chunks": paths.len(), "pagesPerChunk": pages_per_chunk.max(1), "outputs": paths })
                })
                .map_err(|e| e.to_string())
        }
        "insert_blanks" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for insert_blanks");
            };
            let after_every = args.get("afterEvery").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
            wandel_core::insert_blank_pdf_pages(&input, &output, after_every)
                .map(|(pages, bytes)| {
                    json!({ "output": output_str, "pages": pages, "bytes": bytes, "afterEvery": after_every.max(1) })
                })
                .map_err(|e| e.to_string())
        }
        "add_cover" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for add_cover");
            };
            let title = str_arg(args, "title")
                .or_else(|| str_arg(args, "text"))
                .unwrap_or("Document");
            wandel_core::add_pdf_cover_page(
                &input,
                &output,
                title,
                str_arg(args, "subtitle"),
                str_arg(args, "author"),
            )
            .map(|(pages, bytes)| {
                json!({ "output": output_str, "pages": pages, "bytes": bytes, "title": title })
            })
            .map_err(|e| e.to_string())
        }
        "to_long_image" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for to_long_image");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            let gap = args.get("gapPx").and_then(|v| v.as_u64()).unwrap_or(16) as u32;
            wandel_core::convert_pdf_to_long_image(&input, &output, dpi, gap)
                .map(|(pages, width, height, bytes)| {
                    json!({ "output": output_str, "pages": pages, "width": width, "height": height, "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "scan_qr" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for scan_qr");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            wandel_core::scan_pdf_qr_codes(&input, dpi)
                .map(|hits| json!({ "input": input, "count": hits.len(), "codes": hits }))
                .map_err(|e| e.to_string())
        }
        "diff" => {
            let inputs_arr: Vec<PathBuf> = args
                .get("inputs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            let (pdf_a, pdf_b) = if inputs_arr.len() >= 2 {
                (inputs_arr[0].clone(), inputs_arr[1].clone())
            } else if let (Some(a), Some(b)) =
                (str_arg(args, "input"), str_arg(args, "secondInput"))
            {
                if let Err(e) = ctx.validate_path(Path::new(b)) {
                    return ToolCallOutcome::err(e);
                }
                (PathBuf::from(a), PathBuf::from(b))
            } else {
                return ToolCallOutcome::err(
                    "Provide 'inputs': [pdfA, pdfB] or both 'input' and 'secondInput' for diff",
                );
            };
            if action == "extract_bookmarks" {
                let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                    return ToolCallOutcome::err("'input' is required for extract_bookmarks");
                };
                if let Err(e) = ctx.validate_path(&input) {
                    return ToolCallOutcome::err(e);
                }
                return match wandel_core::extract_pdf_bookmarks(&input) {
                    Ok(bms) => ToolCallOutcome::ok(
                        json!({ "input": input, "count": bms.len(), "bookmarks": bms }),
                    ),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                };
            }

            let Some(output_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' is required for diff");
            };
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(150) as u16;
            let threshold = args.get("threshold").and_then(|v| v.as_u64()).unwrap_or(12) as u8;
            wandel_core::compare_pdfs(&pdf_a, &pdf_b, Path::new(output_str), dpi, threshold)
                .map(|res| json!({ "output": output_str, "result": res }))
                .map_err(|e| e.to_string())
        }
        "redact" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for redact");
            };
            if action == "extract_bookmarks" {
                let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                    return ToolCallOutcome::err("'input' is required for extract_bookmarks");
                };
                if let Err(e) = ctx.validate_path(&input) {
                    return ToolCallOutcome::err(e);
                }
                return match wandel_core::extract_pdf_bookmarks(&input) {
                    Ok(bms) => ToolCallOutcome::ok(
                        json!({ "input": input, "count": bms.len(), "bookmarks": bms }),
                    ),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                };
            }

            let Some(output_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' is required for redact");
            };
            let boxes: Vec<wandel_core::NormalizedCrop> = args
                .get("boxes")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let o = item.as_object()?;
                            Some(wandel_core::NormalizedCrop {
                                x: o.get("x")?.as_f64()? as f32,
                                y: o.get("y")?.as_f64()? as f32,
                                width: o.get("width")?.as_f64()? as f32,
                                height: o.get("height")?.as_f64()? as f32,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if boxes.is_empty() {
                return ToolCallOutcome::err(
                    "'boxes' array of {x,y,width,height} is required for redact",
                );
            }
            let pages = str_arg(args, "pages").unwrap_or("");
            let dpi = args.get("dpi").and_then(|v| v.as_u64()).unwrap_or(180) as u16;
            wandel_core::redact_pdf_boxes(&input, Path::new(output_str), &boxes, pages, dpi)
                .map(|(redacted_pages, bytes)| {
                    json!({ "output": output_str, "redactedPages": redacted_pages, "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "extract_links" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for extract_links");
            };
            wandel_core::extract_pdf_links(&input)
                .map(|hits| json!({ "input": input, "count": hits.len(), "links": hits }))
                .map_err(|e| e.to_string())
        }
        "set_bookmarks" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required for set_bookmarks");
            };
            let arr = args
                .get("bookmarks")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut bms = Vec::with_capacity(arr.len());
            for item in &arr {
                let page = item.get("page").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                let title = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let level = item.get("level").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                if !title.is_empty() {
                    bms.push(wandel_core::PdfBookmark { level, title, page });
                }
            }
            wandel_core::set_pdf_bookmarks(&input, &output, &bms)
                .map(|(count, bytes)| json!({ "output": output_str, "bookmarks": count, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        other => Err(format!("Unknown PDF action '{}'", other)),
    };

    match res {
        Ok(v) => ToolCallOutcome::ok(v),
        Err(e) => ToolCallOutcome::err(e),
    }
}

fn tool_image_tools(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("Missing required 'action'");
    };
    if let Some(inp) = str_arg(args, "input") {
        if let Err(e) = ctx.validate_path(Path::new(inp)) {
            return ToolCallOutcome::err(e);
        }
    }
    if let Some(out) = str_arg(args, "output") {
        if let Err(e) = ctx.validate_path(Path::new(out)) {
            return ToolCallOutcome::err(e);
        }
    }
    if let Err(e) = ctx.validate_paths(&path_list_arg(args, "inputs")) {
        return ToolCallOutcome::err(e);
    }

    let fmt = ImageFormat::from_extension(str_arg(args, "format").unwrap_or("png"))
        .unwrap_or(ImageFormat::Png);
    let quality = args.get("quality").and_then(|v| v.as_u64()).unwrap_or(82) as u8;
    let img_settings = ImageSettings {
        format: fmt,
        quality: quality.clamp(1, 100),
        ..Default::default()
    };

    let res: Result<Value, String> = match action {
        "icon_pack" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required");
            };
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' directory is required");
            };
            generate_icon_pack(&input, &out, ctx.ffmpeg_path.as_deref())
                .map(|files| json!({ "count": files.len(), "files": files }))
                .map_err(|e| e.to_string())
        }
        "contact_sheet" => {
            let inputs = path_list_arg(args, "inputs");
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' file is required");
            };
            let opts = ContactSheetOptions {
                columns: args.get("cols").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                cell_size: args.get("cellSize").and_then(|v| v.as_u64()).unwrap_or(400) as u32,
                gap_px: args.get("gapPx").and_then(|v| v.as_u64()).unwrap_or(16) as u32,
                show_labels: args
                    .get("showLabels")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                ..Default::default()
            };
            create_contact_sheet(
                &inputs,
                &out,
                &opts,
                &img_settings,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|bytes| json!({ "output": out, "bytes": bytes, "tiles": inputs.len() }))
            .map_err(|e| e.to_string())
        }
        "compare" => {
            let inputs = path_list_arg(args, "inputs");
            if inputs.len() < 2 {
                return ToolCallOutcome::err("'inputs' requires 2 image paths for compare");
            }
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' file is required");
            };
            let opts = ComparisonOptions {
                vertical: args
                    .get("vertical")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                gap_px: args.get("gapPx").and_then(|v| v.as_u64()).unwrap_or(8) as u32,
                left_label: str_arg(args, "leftLabel").map(String::from),
                right_label: str_arg(args, "rightLabel").map(String::from),
                ..Default::default()
            };
            create_comparison_image(
                &inputs[0],
                &inputs[1],
                &out,
                &opts,
                &img_settings,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|bytes| json!({ "output": out, "bytes": bytes }))
            .map_err(|e| e.to_string())
        }
        "srcset" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required");
            };
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' directory is required");
            };
            generate_responsive_set(&input, &out, &img_settings, ctx.ffmpeg_path.as_deref())
                .map(|r| serde_json::to_value(r).unwrap_or_default())
                .map_err(|e| e.to_string())
        }
        "slice" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required");
            };
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' directory is required");
            };
            let cols = args.get("cols").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
            let rows = args.get("rows").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
            split_image_grid(
                &input,
                &out,
                cols,
                rows,
                &img_settings,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|files| json!({ "count": files.len(), "files": files }))
            .map_err(|e| e.to_string())
        }
        "sprite_sheet" => {
            let inputs = path_list_arg(args, "inputs");
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' file is required");
            };
            let pad = args.get("gapPx").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
            create_sprite_sheet(
                &inputs,
                &out,
                pad,
                &img_settings,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|r| serde_json::to_value(r).unwrap_or_default())
            .map_err(|e| e.to_string())
        }
        "palette" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required");
            };
            let count = args.get("count").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
            extract_color_palette(&input, count, ctx.ffmpeg_path.as_deref())
                .map(|swatches| json!({ "swatches": swatches }))
                .map_err(|e| e.to_string())
        }
        "dedupe" => {
            let inputs = path_list_arg(args, "inputs");
            let threshold = args.get("threshold").and_then(|v| v.as_u64()).unwrap_or(5) as u32;
            let inspected = inspect_paths(
                &inputs,
                ctx.ffmpeg_path.as_deref(),
                ctx.ffprobe_path.as_deref(),
            );
            let img_paths: Vec<PathBuf> = inspected
                .into_iter()
                .filter(|m| m.media_kind == MediaKind::Image)
                .map(|m| PathBuf::from(m.path))
                .collect();
            let groups = find_duplicate_images(&img_paths, threshold, ctx.ffmpeg_path.as_deref());
            Ok(json!({ "scanned": img_paths.len(), "duplicateGroups": groups }))
        }
        "qr" => {
            let Some(content) = str_arg(args, "content") else {
                return ToolCallOutcome::err("'content' is required for qr");
            };
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err(
                    "'output' file (.svg, .png, .webp, .jpg, or .pdf) is required",
                );
            };
            let logo_path = match str_arg(args, "logoPath") {
                Some(lp) => {
                    let p = PathBuf::from(lp);
                    if let Err(e) = ctx.validate_path(&p) {
                        return ToolCallOutcome::err(e);
                    }
                    Some(p)
                }
                None => None,
            };
            let opts = wandel_core::QrOptions {
                dark_hex: str_arg(args, "darkHex").unwrap_or("#111827").to_string(),
                light_hex: str_arg(args, "lightHex").unwrap_or("#ffffff").to_string(),
                gradient_hex: str_arg(args, "gradientHex").map(String::from),
                eye_hex: str_arg(args, "eyeHex").map(String::from),
                transparent_bg: args
                    .get("transparentBg")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                module_style: match str_arg(args, "qrStyle").unwrap_or("square") {
                    "rounded" => wandel_core::QrModuleStyle::Rounded,
                    "dots" => wandel_core::QrModuleStyle::Dots,
                    "diamond" => wandel_core::QrModuleStyle::Diamond,
                    _ => wandel_core::QrModuleStyle::Square,
                },
                eye_style: match str_arg(args, "qrEyeStyle").unwrap_or("square") {
                    "rounded" => wandel_core::QrEyeStyle::Rounded,
                    "circle" => wandel_core::QrEyeStyle::Circle,
                    _ => wandel_core::QrEyeStyle::Square,
                },
                ec_level: match str_arg(args, "qrEcLevel").unwrap_or("medium") {
                    "low" => wandel_core::QrErrorCorrection::Low,
                    "quartile" => wandel_core::QrErrorCorrection::Quartile,
                    "high" => wandel_core::QrErrorCorrection::High,
                    _ => wandel_core::QrErrorCorrection::Medium,
                },
                logo_path,
                logo_scale_percent: args
                    .get("logoScalePercent")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(20.0) as f32,
                frame_label: str_arg(args, "frameLabel").map(String::from),
                ..Default::default()
            };
            let size = args.get("sizePx").and_then(|v| v.as_u64()).unwrap_or(1024) as u32;
            wandel_core::save_styled_qr(content, &opts, size, &out)
                .map(|bytes| json!({ "output": out, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "qr_scan" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' image path is required for qr_scan");
            };
            wandel_core::decode_qr_codes(&input)
                .map(|codes| json!({ "input": input, "count": codes.len(), "codes": codes }))
                .map_err(|e| e.to_string())
        }
        "qr_batch" => {
            let Some(out_dir) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' directory is required for qr_batch");
            };
            let Some(arr) = args.get("entries").and_then(|v| v.as_array()) else {
                return ToolCallOutcome::err(
                    "'entries' array of {label, content} is required for qr_batch",
                );
            };
            let entries: Vec<(String, String)> = arr
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let content = item.get("content").and_then(|v| v.as_str())?;
                    let label = item
                        .get("label")
                        .and_then(|v| v.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| format!("qr_{:03}", i + 1));
                    Some((label, content.to_string()))
                })
                .collect();
            let opts = wandel_core::QrOptions {
                dark_hex: str_arg(args, "darkHex").unwrap_or("#111827").to_string(),
                light_hex: str_arg(args, "lightHex").unwrap_or("#ffffff").to_string(),
                gradient_hex: str_arg(args, "gradientHex").map(String::from),
                eye_hex: str_arg(args, "eyeHex").map(String::from),
                transparent_bg: args
                    .get("transparentBg")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                module_style: match str_arg(args, "qrStyle").unwrap_or("square") {
                    "rounded" => wandel_core::QrModuleStyle::Rounded,
                    "dots" => wandel_core::QrModuleStyle::Dots,
                    "diamond" => wandel_core::QrModuleStyle::Diamond,
                    _ => wandel_core::QrModuleStyle::Square,
                },
                eye_style: match str_arg(args, "qrEyeStyle").unwrap_or("square") {
                    "rounded" => wandel_core::QrEyeStyle::Rounded,
                    "circle" => wandel_core::QrEyeStyle::Circle,
                    _ => wandel_core::QrEyeStyle::Square,
                },
                frame_label: str_arg(args, "frameLabel").map(String::from),
                ..Default::default()
            };
            let size = args.get("sizePx").and_then(|v| v.as_u64()).unwrap_or(1024) as u32;
            let fmt = str_arg(args, "format").unwrap_or("png");
            wandel_core::generate_qr_batch(&entries, &opts, size, fmt, &out_dir)
                .map(
                    |files| json!({ "outputDir": out_dir, "count": files.len(), "outputs": files }),
                )
                .map_err(|e| e.to_string())
        }
        "qr_sheet" => {
            let Some(out_pdf) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' PDF path is required for qr_sheet");
            };
            let Some(arr) = args.get("entries").and_then(|v| v.as_array()) else {
                return ToolCallOutcome::err(
                    "'entries' array of {label, content} is required for qr_sheet",
                );
            };
            let entries: Vec<(String, String)> = arr
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let content = item.get("content").and_then(|v| v.as_str())?;
                    let label = item
                        .get("label")
                        .and_then(|v| v.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| format!("QR {:02}", i + 1));
                    Some((label, content.to_string()))
                })
                .collect();
            let opts = wandel_core::QrOptions {
                dark_hex: str_arg(args, "darkHex").unwrap_or("#111827").to_string(),
                light_hex: str_arg(args, "lightHex").unwrap_or("#ffffff").to_string(),
                gradient_hex: str_arg(args, "gradientHex").map(String::from),
                eye_hex: str_arg(args, "eyeHex").map(String::from),
                module_style: match str_arg(args, "qrStyle").unwrap_or("rounded") {
                    "square" => wandel_core::QrModuleStyle::Square,
                    "dots" => wandel_core::QrModuleStyle::Dots,
                    "diamond" => wandel_core::QrModuleStyle::Diamond,
                    _ => wandel_core::QrModuleStyle::Rounded,
                },
                eye_style: match str_arg(args, "qrEyeStyle").unwrap_or("rounded") {
                    "square" => wandel_core::QrEyeStyle::Square,
                    "circle" => wandel_core::QrEyeStyle::Circle,
                    _ => wandel_core::QrEyeStyle::Rounded,
                },
                frame_label: str_arg(args, "frameLabel").map(String::from),
                ..Default::default()
            };
            let cols = args.get("cols").and_then(|v| v.as_u64()).unwrap_or(3) as usize;
            let rows = args.get("rows").and_then(|v| v.as_u64()).unwrap_or(4) as usize;
            wandel_core::generate_qr_sheet_pdf(&entries, &opts, cols, rows, &out_pdf)
                .map(|(sheets, bytes)| {
                    json!({ "output": out_pdf, "sheets": sheets, "codes": entries.len(), "bytes": bytes })
                })
                .map_err(|e| e.to_string())
        }
        "data_url" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required");
            };
            export_image_data_url(&input, &img_settings, ctx.ffmpeg_path.as_deref())
                .map(|exp| serde_json::to_value(exp).unwrap_or_default())
                .map_err(|e| e.to_string())
        }
        "social_kit" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' is required");
            };
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' directory is required");
            };
            wandel_core::generate_social_kit(
                &input,
                &out,
                img_settings.format,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|files| json!({ "outputDir": out, "count": files.len(), "files": files }))
            .map_err(|e| e.to_string())
        }
        "make_gif" => {
            let inputs = path_list_arg(args, "inputs");
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' GIF path is required");
            };
            let delay_ms = args
                .get("delayMs")
                .or_else(|| args.get("sizePx"))
                .and_then(|v| v.as_u64())
                .unwrap_or(300) as u32;
            let max_w = args
                .get("maxWidth")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            wandel_core::create_animated_gif(
                &inputs,
                &out,
                delay_ms,
                max_w,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|bytes| json!({ "output": out, "frames": inputs.len(), "bytes": bytes }))
            .map_err(|e| e.to_string())
        }
        "gif_frames" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' GIF path is required");
            };
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' directory is required");
            };
            wandel_core::extract_gif_frames(&input, &out, img_settings.format)
                .map(|files| json!({ "outputDir": out, "count": files.len(), "files": files }))
                .map_err(|e| e.to_string())
        }
        "stitch" => {
            let inputs = path_list_arg(args, "inputs");
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' path is required");
            };
            let vertical = str_arg(args, "direction")
                .or_else(|| str_arg(args, "content"))
                .map(|s| !s.eq_ignore_ascii_case("horizontal"))
                .unwrap_or(true);
            let gap = args
                .get("padding")
                .or_else(|| args.get("gapPx"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            let bg = str_arg(args, "lightHex").unwrap_or("#ffffff");
            wandel_core::stitch_images(
                &inputs,
                &out,
                vertical,
                gap,
                bg,
                &img_settings,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|bytes| json!({ "output": out, "count": inputs.len(), "bytes": bytes }))
            .map_err(|e| e.to_string())
        }
        "lqip" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' image path is required");
            };
            let w = args.get("sizePx").and_then(|v| v.as_u64()).unwrap_or(24) as u32;
            wandel_core::generate_lqip(&input, w, ctx.ffmpeg_path.as_deref())
                .map(|exp| serde_json::to_value(exp).unwrap_or_default())
                .map_err(|e| e.to_string())
        }
        "diff" => {
            let inputs = path_list_arg(args, "inputs");
            if inputs.len() < 2 {
                return ToolCallOutcome::err("'inputs' requires 2 image paths for diff");
            }
            let Some(out) = str_arg(args, "output").map(PathBuf::from) else {
                return ToolCallOutcome::err("'output' PNG path is required");
            };
            let threshold = args
                .get("threshold")
                .and_then(|v| v.as_u64())
                .unwrap_or(10)
                .min(255) as u8;
            wandel_core::create_pixel_diff(
                &inputs[0],
                &inputs[1],
                &out,
                threshold,
                ctx.ffmpeg_path.as_deref(),
            )
            .map(|r| {
                json!({
                    "output": r.output_path,
                    "width": r.width,
                    "height": r.height,
                    "changedPixels": r.changed_pixels,
                    "totalPixels": r.total_pixels,
                    "diffPercent": r.diff_percent
                })
            })
            .map_err(|e| e.to_string())
        }
        other => Err(format!("Unknown image action '{}'", other)),
    };

    match res {
        Ok(v) => ToolCallOutcome::ok(v),
        Err(e) => ToolCallOutcome::err(e),
    }
}

fn tool_media_tools(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    let Some(ffmpeg) = ctx.ffmpeg_path.as_deref() else {
        return ToolCallOutcome::err("FFmpeg binary not found on host");
    };
    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("Missing required 'action'");
    };
    if action == "extract_bookmarks" {
        let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
            return ToolCallOutcome::err("'input' is required for extract_bookmarks");
        };
        if let Err(e) = ctx.validate_path(&input) {
            return ToolCallOutcome::err(e);
        }
        return match wandel_core::extract_pdf_bookmarks(&input) {
            Ok(bms) => {
                ToolCallOutcome::ok(json!({ "input": input, "count": bms.len(), "bookmarks": bms }))
            }
            Err(e) => ToolCallOutcome::err(e.to_string()),
        };
    }

    let Some(output_str) = str_arg(args, "output") else {
        return ToolCallOutcome::err("Missing required 'output' path");
    };
    let output = PathBuf::from(output_str);
    if let Err(e) = ctx.validate_path(&output) {
        return ToolCallOutcome::err(e);
    }
    for key in ["input", "cover", "audio"] {
        if let Some(p) = str_arg(args, key) {
            if let Err(e) = ctx.validate_path(Path::new(p)) {
                return ToolCallOutcome::err(e);
            }
        }
    }
    if let Err(e) = ctx.validate_paths(&path_list_arg(args, "inputs")) {
        return ToolCallOutcome::err(e);
    }

    let res: Result<Value, String> = match action {
        "merge_videos" => {
            let inputs = path_list_arg(args, "inputs");
            merge_videos(
                &inputs,
                &output,
                &VideoSettings::default(),
                &ctx.hardware,
                ffmpeg,
            )
            .map(|bytes| json!({ "output": output_str, "bytes": bytes, "count": inputs.len() }))
            .map_err(|e| e.to_string())
        }
        "merge_audio" => {
            let inputs = path_list_arg(args, "inputs");
            merge_audio(&inputs, &output, &VideoSettings::default(), ffmpeg)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "count": inputs.len() }))
                .map_err(|e| e.to_string())
        }
        "storyboard" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' video path is required");
            };
            let frames = args.get("frames").and_then(|v| v.as_u64()).unwrap_or(9) as u32;
            let cols = args.get("cols").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
            create_video_storyboard(
                &input,
                &output,
                frames,
                cols,
                ffmpeg,
                ctx.ffprobe_path.as_deref(),
            )
            .map(|bytes| json!({ "output": output_str, "bytes": bytes, "frames": frames }))
            .map_err(|e| e.to_string())
        }
        "extract_frames" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' video path is required");
            };
            let fps = args.get("fps").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            let fmt = str_arg(args, "format").unwrap_or("png");
            extract_video_frames(&input, &output, fps, fmt, ffmpeg)
                .map(|files| json!({ "outputDir": output_str, "count": files.len(), "files": files }))
                .map_err(|e| e.to_string())
        }
        "waveform" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' audio path is required");
            };
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1200) as u32;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(320) as u32;
            let color = str_arg(args, "colorHex").unwrap_or("#6366f1");
            let bg = str_arg(args, "bgHex").unwrap_or("#18181b");
            create_audio_waveform(&input, &output, w, h, color, bg, ffmpeg)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "width": w, "height": h }))
                .map_err(|e| e.to_string())
        }
        "slideshow" => {
            let inputs = path_list_arg(args, "inputs");
            let secs = args.get("seconds").and_then(|v| v.as_f64()).unwrap_or(3.0) as f32;
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as u32;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as u32;
            let audio = str_arg(args, "audio").map(PathBuf::from);
            create_slideshow_video(&inputs, &output, secs, w, h, audio.as_deref(), ffmpeg)
                .map(
                    |bytes| json!({ "output": output_str, "bytes": bytes, "slides": inputs.len() }),
                )
                .map_err(|e| e.to_string())
        }
        "audiogram" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' audio path is required");
            };
            let Some(cover) = str_arg(args, "cover").map(PathBuf::from) else {
                return ToolCallOutcome::err("'cover' image path is required");
            };
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(720) as u32;
            create_podcast_video(&input, &cover, &output, w, h, ffmpeg)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "split_segments" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' media path is required");
            };
            let secs = args.get("seconds").and_then(|v| v.as_f64()).unwrap_or(60.0) as f32;
            split_media_segments(&input, &output, secs, ffmpeg)
                .map(|parts| json!({ "outputDir": output_str, "count": parts.len(), "parts": parts }))
                .map_err(|e| e.to_string())
        }
        "poster" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' video path is required");
            };
            let at = args.get("seconds").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            wandel_core::extract_video_poster(&input, &output, at, ffmpeg)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "preview_frame_fx" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' video path is required");
            };
            let at = args.get("seconds").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mut vs = VideoSettings {
                brightness: args
                    .get("videoBrightness")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32,
                contrast: args
                    .get("videoContrast")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0) as f32,
                saturation: args
                    .get("videoSaturation")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0) as f32,
                video_noir: args
                    .get("videoNoir")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                cinema_bars: args
                    .get("cinemaBars")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                ..Default::default()
            };
            if let Some(vf) = str_arg(args, "videoFilter") {
                vs.color_filter = match vf {
                    "cinematic" => wandel_core::VideoColorFilter::Cinematic,
                    "vintage" => wandel_core::VideoColorFilter::Vintage,
                    "vivid" => wandel_core::VideoColorFilter::Vivid,
                    "warm" => wandel_core::VideoColorFilter::Warm,
                    "cool" => wandel_core::VideoColorFilter::Cool,
                    "bw_tonal" => wandel_core::VideoColorFilter::BwTonal,
                    "super8" => wandel_core::VideoColorFilter::Super8,
                    _ => wandel_core::VideoColorFilter::None,
                };
            }
            wandel_core::preview_video_frame_fx(&input, at, &vs, ffmpeg)
                .and_then(|png_bytes| {
                    if let Some(parent) = output.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&output, &png_bytes)?;
                    Ok(png_bytes.len() as u64)
                })
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "seconds": at }))
                .map_err(|e| e.to_string())
        }
        "convert_subtitles" => {
            let Some(input) = str_arg(args, "input").map(PathBuf::from) else {
                return ToolCallOutcome::err("'input' subtitle path is required");
            };
            let offset = args
                .get("offsetSecs")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            wandel_core::parse_subtitle_file(&input, offset)
                .and_then(|cues| wandel_core::save_subtitle_file(&cues, &output))
                .map(|count| json!({ "output": output_str, "cues": count, "offsetSecs": offset }))
                .map_err(|e| e.to_string())
        }
        "script_to_subtitles" => {
            let Some(text) = str_arg(args, "text") else {
                return ToolCallOutcome::err("'text' voiceover script is required");
            };
            let duration = args.get("seconds").and_then(|v| v.as_f64()).unwrap_or(15.0);
            let max_chars = args.get("maxChars").and_then(|v| v.as_u64()).unwrap_or(32) as usize;
            let cues = wandel_core::generate_srt_from_text(text, duration, max_chars);
            wandel_core::save_subtitle_file(&cues, &output)
                .map(|count| json!({ "output": output_str, "cues": count, "durationSecs": duration }))
                .map_err(|e| e.to_string())
        }
        "compare_videos" => {
            let inputs: Vec<PathBuf> = args
                .get("inputs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            if inputs.len() < 2 {
                return ToolCallOutcome::err(
                    "'inputs' must contain 2 video paths for compare_videos",
                );
            }
            let vertical = args
                .get("vertical")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            wandel_core::create_comparison_video(&inputs[0], &inputs[1], &output, vertical, ffmpeg)
                .map(|bytes| json!({ "output": output_str, "bytes": bytes, "vertical": vertical }))
                .map_err(|e| e.to_string())
        }
        "pip_video" => {
            let inputs: Vec<PathBuf> = args
                .get("inputs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            if inputs.len() < 2 {
                return ToolCallOutcome::err(
                    "'inputs' must contain [main, overlay] video paths for pip_video",
                );
            }
            let pos = parse_watermark_pos(str_arg(args, "position"));
            let scale = args
                .get("scalePercent")
                .and_then(|v| v.as_f64())
                .unwrap_or(28.0) as f32;
            let margin = args.get("marginPx").and_then(|v| v.as_u64()).unwrap_or(24) as u32;
            wandel_core::create_pip_video(
                &inputs[0], &inputs[1], &output, pos, scale, margin, ffmpeg,
            )
            .map(|bytes| json!({ "output": output_str, "bytes": bytes }))
            .map_err(|e| e.to_string())
        }
        "video_grid" => {
            let inputs: Vec<PathBuf> = args
                .get("inputs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            if inputs.len() < 2 {
                return ToolCallOutcome::err(
                    "'inputs' must contain 2 to 4 video paths for video_grid",
                );
            }
            let tw = args
                .get("tileWidth")
                .and_then(|v| v.as_u64())
                .unwrap_or(640) as u32;
            let th = args
                .get("tileHeight")
                .and_then(|v| v.as_u64())
                .unwrap_or(360) as u32;
            wandel_core::create_video_grid(&inputs, &output, tw, th, ffmpeg)
                .map(|bytes| json!({ "output": output_str, "count": inputs.len().min(4), "bytes": bytes }))
                .map_err(|e| e.to_string())
        }
        "xfade_videos" => {
            let inputs: Vec<PathBuf> = args
                .get("inputs")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            if inputs.len() < 2 {
                return ToolCallOutcome::err(
                    "'inputs' must contain at least 2 video paths for xfade_videos",
                );
            }
            let transition = str_arg(args, "transition").unwrap_or("fade");
            let dur = args
                .get("durationSecs")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.75) as f32;
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(720) as u32;
            wandel_core::create_crossfade_video(
                &inputs,
                &output,
                transition,
                dur,
                w,
                h,
                ffmpeg,
                ctx.ffprobe_path.as_deref(),
            )
            .map(|bytes| {
                json!({ "output": output_str, "count": inputs.len(), "transition": transition, "bytes": bytes })
            })
            .map_err(|e| e.to_string())
        }
        "title_card" => {
            let Some(title) = str_arg(args, "title") else {
                return ToolCallOutcome::err("'title' is required for title_card");
            };
            let subtitle = str_arg(args, "subtitle");
            let bg = str_arg(args, "bgHex").unwrap_or("#0f172a");
            let accent = str_arg(args, "accentHex").unwrap_or("#6366f1");
            let dur = args
                .get("durationSecs")
                .and_then(|v| v.as_f64())
                .unwrap_or(3.5) as f32;
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(1280) as u32;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(720) as u32;
            wandel_core::create_title_card_video(
                title, subtitle, bg, accent, dur, w, h, &output, ffmpeg,
            )
            .map(|bytes| json!({ "output": output_str, "bytes": bytes }))
            .map_err(|e| e.to_string())
        }
        other => Err(format!("Unknown media action '{}'", other)),
    };

    match res {
        Ok(v) => ToolCallOutcome::ok(v),
        Err(e) => ToolCallOutcome::err(e),
    }
}

fn tool_audio_tags(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    use wandel_core::{AudioTagPatch, AutoNumberOptions, CoverPatch, FieldPatch, TagTextTransform};

    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("Missing required 'action'");
    };

    let mut paths: Vec<PathBuf> = args
        .get("inputs")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(PathBuf::from))
                .collect()
        })
        .unwrap_or_default();
    if let Some(inp) = str_arg(args, "input") {
        if paths.is_empty() {
            paths.push(PathBuf::from(inp));
        }
    }
    if paths.is_empty() {
        return ToolCallOutcome::err("Provide 'input' or 'inputs' audio file path(s)");
    }
    if let Err(e) = ctx.validate_paths(&paths) {
        return ToolCallOutcome::err(e);
    }

    match action {
        "read" => {
            let infos = wandel_core::read_audio_tags_batch(&paths);
            ToolCallOutcome::ok(json!({ "count": infos.len(), "files": infos }))
        }
        "write" => {
            let str_patch = |key: &str| -> FieldPatch<String> {
                match args.get(key) {
                    None => FieldPatch::Keep,
                    Some(Value::Null) => FieldPatch::Clear,
                    Some(Value::String(s)) if s.is_empty() => FieldPatch::Clear,
                    Some(Value::String(s)) => FieldPatch::Set(s.clone()),
                    _ => FieldPatch::Keep,
                }
            };
            let u32_patch = |key: &str| -> FieldPatch<u32> {
                match args.get(key) {
                    None => FieldPatch::Keep,
                    Some(Value::Null) => FieldPatch::Clear,
                    Some(v) => v
                        .as_u64()
                        .map(|n| FieldPatch::Set(n as u32))
                        .unwrap_or(FieldPatch::Keep),
                }
            };
            let cover = if args
                .get("clearCover")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                CoverPatch::Clear
            } else if let Some(cp) = str_arg(args, "coverPath") {
                if let Err(e) = ctx.validate_path(Path::new(cp)) {
                    return ToolCallOutcome::err(e);
                }
                CoverPatch::SetPath(PathBuf::from(cp))
            } else {
                CoverPatch::Keep
            };
            let text_transform = match str_arg(args, "textTransform").unwrap_or("none") {
                "title_case" => TagTextTransform::TitleCase,
                "uppercase" => TagTextTransform::Uppercase,
                "lowercase" => TagTextTransform::Lowercase,
                "trim" => TagTextTransform::Trim,
                "underscores_to_spaces" => TagTextTransform::UnderscoresToSpaces,
                _ => TagTextTransform::None,
            };
            let custom_tags_patch = match args.get("customTags") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(v) => {
                    match serde_json::from_value::<Vec<wandel_core::CustomMetadataTag>>(v.clone()) {
                        Ok(list) => FieldPatch::Set(list),
                        Err(_) => FieldPatch::Keep,
                    }
                }
            };
            let patch = AudioTagPatch {
                title: str_patch("title"),
                artist: str_patch("artist"),
                album: str_patch("album"),
                album_artist: str_patch("albumArtist"),
                year: u32_patch("year"),
                track_number: u32_patch("trackNumber"),
                track_total: u32_patch("trackTotal"),
                disc_number: u32_patch("discNumber"),
                disc_total: u32_patch("discTotal"),
                genre: str_patch("genre"),
                composer: str_patch("composer"),
                comment: str_patch("comment"),
                bpm: u32_patch("bpm"),
                lyrics: str_patch("lyrics"),
                copyright: str_patch("copyright"),
                encoded_by: str_patch("encodedBy"),
                custom_tags: custom_tags_patch,
                cover,
                text_transform,
            };
            let auto_opt = if args
                .get("autoNumber")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                Some(AutoNumberOptions {
                    start_at: args.get("startAt").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
                    set_total: true,
                    disc_number: None,
                    disc_total: None,
                })
            } else {
                None
            };
            let res = wandel_core::write_audio_tags_batch(&paths, &patch, auto_opt.as_ref());
            ToolCallOutcome::ok(json!(res))
        }
        "from_filename" => {
            let pattern = str_arg(args, "pattern").unwrap_or("{track} - {artist} - {title}");
            let dry_run = args
                .get("dryRun")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if dry_run {
                match wandel_core::preview_tags_from_filenames(&paths, pattern) {
                    Ok(list) => ToolCallOutcome::ok(json!({ "dryRun": true, "previews": list })),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            } else {
                match wandel_core::apply_tags_from_filenames(&paths, pattern) {
                    Ok(res) => ToolCallOutcome::ok(json!(res)),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            }
        }
        "rename_from_tags" => {
            let pattern = str_arg(args, "pattern").unwrap_or("{track:02} - {title}");
            let dry_run = args
                .get("dryRun")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if dry_run {
                match wandel_core::preview_rename_from_tags(&paths, pattern) {
                    Ok(list) => ToolCallOutcome::ok(json!({ "dryRun": true, "previews": list })),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            } else {
                match wandel_core::apply_rename_from_tags(&paths, pattern) {
                    Ok(renamed) => ToolCallOutcome::ok(json!({
                        "renamedCount": renamed.len(),
                        "renamed": renamed.iter().map(|(o, n)| json!({ "from": o, "to": n })).collect::<Vec<_>>()
                    })),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            }
        }
        "extract_cover" => {
            let Some(out_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' is required for extract_cover");
            };
            if let Err(e) = ctx.validate_path(Path::new(out_str)) {
                return ToolCallOutcome::err(e);
            }
            match wandel_core::extract_audio_cover(&paths[0], Path::new(out_str)) {
                Ok(bytes) => ToolCallOutcome::ok(json!({ "output": out_str, "bytes": bytes })),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "strip" => {
            let res = wandel_core::strip_audio_tags_batch(&paths);
            ToolCallOutcome::ok(json!(res))
        }
        "export_csv" => {
            let Some(out_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' CSV path is required for export_csv");
            };
            if let Err(e) = ctx.validate_path(Path::new(out_str)) {
                return ToolCallOutcome::err(e);
            }
            match wandel_core::export_audio_tags_csv(&paths, Path::new(out_str)) {
                Ok((count, bytes)) => ToolCallOutcome::ok(
                    json!({ "output": out_str, "count": count, "bytes": bytes }),
                ),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "import_csv" => match wandel_core::import_audio_tags_csv(&paths[0]) {
            Ok(res) => ToolCallOutcome::ok(json!(res)),
            Err(e) => ToolCallOutcome::err(e.to_string()),
        },
        other => ToolCallOutcome::err(format!("Unknown audio tags action '{}'", other)),
    }
}

fn tool_image_meta(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    use wandel_core::{DigitalSourceType, FieldPatch, ImageMetaPatch};

    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("'action' is required for wandel_image_meta");
    };

    let mut paths: Vec<PathBuf> = args
        .get("inputs")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(PathBuf::from))
                .collect()
        })
        .unwrap_or_default();
    if let Some(inp) = str_arg(args, "input") {
        if paths.is_empty() {
            paths.push(PathBuf::from(inp));
        }
    }
    if paths.is_empty() {
        return ToolCallOutcome::err("Provide 'input' or 'inputs' image file path(s)");
    }
    if let Err(e) = ctx.validate_paths(&paths) {
        return ToolCallOutcome::err(e);
    }

    match action {
        "read" => {
            let infos = wandel_core::read_image_meta_batch(&paths);
            ToolCallOutcome::ok(json!({ "count": infos.len(), "files": infos }))
        }
        "write" => {
            let str_patch = |key: &str| -> FieldPatch<String> {
                match args.get(key) {
                    None => FieldPatch::Keep,
                    Some(Value::Null) => FieldPatch::Clear,
                    Some(Value::String(s)) if s.is_empty() => FieldPatch::Clear,
                    Some(Value::String(s)) => FieldPatch::Set(s.clone()),
                    _ => FieldPatch::Keep,
                }
            };
            let keywords = match args.get("keywords") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(Value::Array(arr)) => {
                    let list: Vec<String> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect();
                    if list.is_empty() {
                        FieldPatch::Clear
                    } else {
                        FieldPatch::Set(list)
                    }
                }
                _ => FieldPatch::Keep,
            };
            let rating = match args.get("rating") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(v) => v
                    .as_u64()
                    .map(|n| FieldPatch::Set((n as u8).min(5)))
                    .unwrap_or(FieldPatch::Keep),
            };
            let digital_source_type = match args.get("digitalSourceType") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(Value::String(s)) => FieldPatch::Set(DigitalSourceType::from_iptc_uri(s)),
                _ => FieldPatch::Keep,
            };
            let allow_ai_training = match args.get("allowAiTraining") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(Value::Bool(b)) => FieldPatch::Set(*b),
                _ => FieldPatch::Keep,
            };
            let strip_exif_gps = args
                .get("stripExifGps")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let custom_tags_patch = match args.get("customTags") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(v) => {
                    match serde_json::from_value::<Vec<wandel_core::CustomMetadataTag>>(v.clone()) {
                        Ok(list) => FieldPatch::Set(list),
                        Err(_) => FieldPatch::Keep,
                    }
                }
            };
            let patch = ImageMetaPatch {
                title: str_patch("title"),
                description: str_patch("description"),
                creator: str_patch("creator"),
                copyright: str_patch("copyright"),
                credit: str_patch("credit"),
                keywords,
                rating,
                software: str_patch("software"),
                date_created: str_patch("dateCreated"),
                city: str_patch("city"),
                country: str_patch("country"),
                web_statement: str_patch("webStatement"),
                digital_source_type,
                ai_generator: str_patch("aiGenerator"),
                ai_model: str_patch("aiModel"),
                ai_prompt: str_patch("aiPrompt"),
                ai_seed: str_patch("aiSeed"),
                allow_ai_training,
                custom_tags: custom_tags_patch,
                strip_exif_gps,
            };
            let res = wandel_core::write_image_meta_batch(&paths, &patch);
            ToolCallOutcome::ok(json!(res))
        }
        "strip_gps" => {
            let res = wandel_core::strip_image_gps_batch(&paths);
            ToolCallOutcome::ok(json!(res))
        }
        "strip_all" => {
            let res = wandel_core::strip_image_meta_batch(&paths);
            ToolCallOutcome::ok(json!(res))
        }
        "export_csv" => {
            let Some(out_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' CSV path is required for export_csv");
            };
            if let Err(e) = ctx.validate_path(Path::new(out_str)) {
                return ToolCallOutcome::err(e);
            }
            match wandel_core::export_image_meta_csv(&paths, Path::new(out_str)) {
                Ok((count, bytes)) => ToolCallOutcome::ok(
                    json!({ "output": out_str, "count": count, "bytes": bytes }),
                ),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "import_csv" => match wandel_core::import_image_meta_csv(&paths[0]) {
            Ok(res) => ToolCallOutcome::ok(json!(res)),
            Err(e) => ToolCallOutcome::err(e.to_string()),
        },
        "auto_detect_ai" => {
            let res = wandel_core::auto_detect_and_apply_ai_meta_batch(&paths);
            ToolCallOutcome::ok(json!(res))
        }
        "rename_from_meta" => {
            let pattern = str_arg(args, "pattern").unwrap_or("{date}_{title}_{seq:03}");
            let dry_run = args
                .get("dryRun")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if dry_run {
                match wandel_core::preview_rename_images_from_meta(&paths, pattern) {
                    Ok(list) => ToolCallOutcome::ok(json!({ "dryRun": true, "previews": list })),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            } else {
                match wandel_core::apply_rename_images_from_meta(&paths, pattern) {
                    Ok(renamed) => ToolCallOutcome::ok(json!({
                        "renamedCount": renamed.len(),
                        "renamed": renamed.iter().map(|(o, n)| json!({ "from": o, "to": n })).collect::<Vec<_>>()
                    })),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            }
        }
        other => ToolCallOutcome::err(format!("Unknown image meta action '{}'", other)),
    }
}

fn tool_video_meta(ctx: &McpContext, args: &Value) -> ToolCallOutcome {
    use wandel_core::{DigitalSourceType, FieldPatch, VideoChapter, VideoMetaPatch};

    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("'action' is required for wandel_video_meta");
    };
    let mut paths: Vec<PathBuf> = args
        .get("inputs")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(PathBuf::from))
                .collect()
        })
        .unwrap_or_default();
    if let Some(inp) = str_arg(args, "input") {
        if paths.is_empty() {
            paths.push(PathBuf::from(inp));
        }
    }
    if paths.is_empty() {
        return ToolCallOutcome::err("Provide 'input' or 'inputs' video file path(s)");
    }
    if let Err(e) = ctx.validate_paths(&paths) {
        return ToolCallOutcome::err(e);
    }

    let Some(ref ffprobe) = ctx.ffprobe_path else {
        return ToolCallOutcome::err("ffprobe is required for wandel_video_meta");
    };

    match action {
        "read" => {
            let infos = wandel_core::read_video_meta_batch(&paths, ffprobe);
            ToolCallOutcome::ok(json!({ "count": infos.len(), "files": infos }))
        }
        "write" | "set_chapters" => {
            let Some(ref ffmpeg) = ctx.ffmpeg_path else {
                return ToolCallOutcome::err("FFmpeg is required to write video metadata");
            };
            let str_patch = |key: &str| -> FieldPatch<String> {
                match args.get(key) {
                    None => FieldPatch::Keep,
                    Some(Value::Null) => FieldPatch::Clear,
                    Some(Value::String(s)) if s.is_empty() => FieldPatch::Clear,
                    Some(Value::String(s)) => FieldPatch::Set(s.clone()),
                    _ => FieldPatch::Keep,
                }
            };
            let chapters = if let Some(txt) = str_arg(args, "chaptersText") {
                let dur = wandel_core::read_video_meta(&paths[0], ffprobe)
                    .map(|m| m.duration_secs)
                    .unwrap_or(60.0);
                FieldPatch::Set(wandel_core::parse_youtube_chapters(txt, dur))
            } else {
                match args.get("chapters") {
                    None => FieldPatch::Keep,
                    Some(Value::Null) => FieldPatch::Clear,
                    Some(Value::Array(arr)) => {
                        let list: Vec<VideoChapter> = arr
                            .iter()
                            .filter_map(|c| {
                                Some(VideoChapter {
                                    start_secs: c.get("startSecs")?.as_f64()?,
                                    end_secs: c.get("endSecs")?.as_f64()?,
                                    title: c.get("title")?.as_str()?.to_string(),
                                })
                            })
                            .collect();
                        FieldPatch::Set(list)
                    }
                    _ => FieldPatch::Keep,
                }
            };
            let digital_source_type = match args.get("digitalSourceType") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(Value::String(s)) => FieldPatch::Set(DigitalSourceType::from_iptc_uri(s)),
                _ => FieldPatch::Keep,
            };
            let custom_tags_patch = match args.get("customTags") {
                None => FieldPatch::Keep,
                Some(Value::Null) => FieldPatch::Clear,
                Some(v) => {
                    match serde_json::from_value::<Vec<wandel_core::CustomMetadataTag>>(v.clone()) {
                        Ok(list) => FieldPatch::Set(list),
                        Err(_) => FieldPatch::Keep,
                    }
                }
            };
            let patch = VideoMetaPatch {
                title: str_patch("title"),
                artist: str_patch("artist"),
                album: str_patch("album"),
                date: str_patch("date"),
                genre: str_patch("genre"),
                comment: str_patch("comment"),
                description: str_patch("description"),
                copyright: str_patch("copyright"),
                digital_source_type,
                ai_generator: str_patch("aiGenerator"),
                ai_model: str_patch("aiModel"),
                ai_prompt: str_patch("aiPrompt"),
                chapters,
                custom_tags: custom_tags_patch,
            };
            let res = wandel_core::write_video_meta_batch(&paths, &patch, ffmpeg, ffprobe);
            ToolCallOutcome::ok(json!(res))
        }
        "strip_all" => {
            let Some(ref ffmpeg) = ctx.ffmpeg_path else {
                return ToolCallOutcome::err("FFmpeg is required to strip video metadata");
            };
            let res = wandel_core::strip_video_meta_batch(&paths, ffmpeg);
            ToolCallOutcome::ok(json!(res))
        }
        "export_csv" => {
            let Some(out_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' CSV path is required for export_csv");
            };
            if let Err(e) = ctx.validate_path(Path::new(out_str)) {
                return ToolCallOutcome::err(e);
            }
            match wandel_core::export_video_meta_csv(&paths, Path::new(out_str), ffprobe) {
                Ok((count, bytes)) => ToolCallOutcome::ok(
                    json!({ "output": out_str, "count": count, "bytes": bytes }),
                ),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "import_csv" => {
            let Some(ref ffmpeg) = ctx.ffmpeg_path else {
                return ToolCallOutcome::err("FFmpeg is required to import video metadata CSV");
            };
            match wandel_core::import_video_meta_csv(&paths[0], ffmpeg, ffprobe) {
                Ok(res) => ToolCallOutcome::ok(json!(res)),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        other => ToolCallOutcome::err(format!("Unknown video meta action '{}'", other)),
    }
}

fn tool_video_editor(ctx: &McpContext, args: &Value, cancel: Arc<AtomicBool>) -> ToolCallOutcome {
    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("'action' is required for wandel_video_editor");
    };

    match action {
        "list_transitions" => {
            let list = wandel_core::list_video_transitions();
            let top10: Vec<_> = list.iter().filter(|t| t.top10).collect();
            ToolCallOutcome::ok(json!({
                "count": list.len(),
                "top10": top10,
                "transitions": list
            }))
        }
        "extract_clip_audio" => {
            let Some(ref ffmpeg) = ctx.ffmpeg_path else {
                return ToolCallOutcome::err("FFmpeg is required for extract_clip_audio");
            };
            let Some(inp) = str_arg(args, "input") else {
                return ToolCallOutcome::err("'input' video path is required");
            };
            let Some(out) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' audio path (.m4a) is required");
            };
            if let Err(e) = ctx.validate_path(Path::new(inp)) {
                return ToolCallOutcome::err(e);
            }
            if let Err(e) = ctx.validate_path(Path::new(out)) {
                return ToolCallOutcome::err(e);
            }
            match wandel_core::extract_clip_audio(
                Path::new(inp),
                Path::new(out),
                ffmpeg,
                ctx.ffprobe_path.as_deref(),
            ) {
                Ok((dur, bytes)) => ToolCallOutcome::ok(
                    json!({ "output": out, "durationSecs": dur, "bytes": bytes }),
                ),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "render_project" => {
            let Some(ref ffmpeg) = ctx.ffmpeg_path else {
                return ToolCallOutcome::err("FFmpeg is required for render_project");
            };
            let Some(out_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' path is required for render_project");
            };
            let Some(proj_val) = args.get("project") else {
                return ToolCallOutcome::err("'project' TimelineProject JSON is required");
            };
            let proj: wandel_core::TimelineProject = match serde_json::from_value(proj_val.clone())
            {
                Ok(p) => p,
                Err(e) => return ToolCallOutcome::err(format!("Invalid TimelineProject: {}", e)),
            };
            if let Err(e) = ctx.validate_path(Path::new(out_str)) {
                return ToolCallOutcome::err(e);
            }
            let mut check_paths: Vec<PathBuf> = proj
                .clips
                .iter()
                .filter(|c| !c.path.is_empty())
                .map(|c| PathBuf::from(&c.path))
                .collect();
            for at in &proj.audio_tracks {
                check_paths.push(PathBuf::from(&at.path));
            }
            if let Err(e) = ctx.validate_paths(&check_paths) {
                return ToolCallOutcome::err(e);
            }
            match wandel_core::render_timeline_project(
                &proj,
                Path::new(out_str),
                &ctx.hardware,
                ffmpeg,
                ctx.ffprobe_path.as_deref(),
                &cancel,
                |_, _| {},
            ) {
                Ok(res) => ToolCallOutcome::ok(json!(res)),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        other => ToolCallOutcome::err(format!("Unknown video editor action '{}'", other)),
    }
}

fn tool_tts(ctx: &McpContext, args: &Value, cancel: Arc<AtomicBool>) -> ToolCallOutcome {
    let Some(action) = str_arg(args, "action") else {
        return ToolCallOutcome::err("'action' is required for wandel_tts");
    };
    match action {
        "list_voices" => ToolCallOutcome::ok(json!({
            "voices": wandel_core::list_all_tts_voices()
        })),
        "list_models" => {
            let cat = str_arg(args, "category").and_then(|c| match c {
                "tts" => Some(wandel_core::AiModelCategory::Tts),
                "llm" => Some(wandel_core::AiModelCategory::Llm),
                "stt" => Some(wandel_core::AiModelCategory::Stt),
                _ => None,
            });
            let refresh = args
                .get("refreshRemote")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let base_url = str_arg(args, "baseUrl");
            ToolCallOutcome::ok(json!({
                "models": wandel_core::list_ai_models_with_base(cat, refresh, base_url)
            }))
        }
        "download_model" => {
            let Some(model_id) = str_arg(args, "modelId") else {
                return ToolCallOutcome::err("'modelId' is required for download_model");
            };
            let base_url = str_arg(args, "baseUrl");
            match wandel_core::download_ai_model_with_base(model_id, base_url, &cancel, |_| {}) {
                Ok(status) => ToolCallOutcome::ok(json!(status)),
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "delete_model" => {
            let Some(model_id) = str_arg(args, "modelId") else {
                return ToolCallOutcome::err("'modelId' is required for delete_model");
            };
            match wandel_core::delete_ai_model(model_id) {
                Ok(freed) => {
                    ToolCallOutcome::ok(json!({ "deleted": model_id, "freedBytes": freed }))
                }
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        "synthesize" | "pdf_to_audiobook" => {
            let Some(ffmpeg) = ctx.ffmpeg_path.as_deref() else {
                return ToolCallOutcome::err("FFmpeg is required for TTS audio mastering.");
            };
            let Some(out_str) = str_arg(args, "output") else {
                return ToolCallOutcome::err("'output' path is required");
            };
            let out_path = Path::new(out_str);
            if let Err(e) = ctx.validate_path(out_path) {
                return ToolCallOutcome::err(e);
            }
            let eng = match str_arg(args, "engine").unwrap_or("auto") {
                "system" => wandel_core::TtsEngineKind::System,
                "piper" => wandel_core::TtsEngineKind::Piper,
                "kokoro" => wandel_core::TtsEngineKind::Kokoro,
                _ => wandel_core::TtsEngineKind::Auto,
            };
            let fmt = match out_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp3")
                .to_lowercase()
                .as_str()
            {
                "wav" => wandel_core::TtsAudioFormat::Wav,
                "m4a" => wandel_core::TtsAudioFormat::M4a,
                "flac" => wandel_core::TtsAudioFormat::Flac,
                "ogg" => wandel_core::TtsAudioFormat::Ogg,
                _ => wandel_core::TtsAudioFormat::Mp3,
            };
            let opts = wandel_core::TtsOptions {
                text: str_arg(args, "text").unwrap_or("").to_string(),
                engine: eng,
                voice_id: str_arg(args, "voiceId").map(String::from),
                speed: args.get("speed").and_then(|v| v.as_f64()).unwrap_or(1.0),
                pitch_semitones: args
                    .get("pitchSemitones")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0),
                format: fmt,
                normalize_lufs: args
                    .get("normalizeLufs")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                generate_srt: args
                    .get("generateSrt")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                branding: wandel_core::MediaBrandingSettings::default(),
            };
            if action == "pdf_to_audiobook" {
                let Some(inp_str) = str_arg(args, "input") else {
                    return ToolCallOutcome::err(
                        "'input' PDF path is required for pdf_to_audiobook",
                    );
                };
                let inp_path = Path::new(inp_str);
                if let Err(e) = ctx.validate_path(inp_path) {
                    return ToolCallOutcome::err(e);
                }
                match wandel_core::pdf_to_audiobook(
                    inp_path,
                    opts,
                    out_path,
                    ffmpeg,
                    ctx.ffprobe_path.as_deref(),
                ) {
                    Ok(res) => ToolCallOutcome::ok(json!(res)),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            } else {
                match wandel_core::synthesize_tts(
                    &opts,
                    out_path,
                    ffmpeg,
                    ctx.ffprobe_path.as_deref(),
                ) {
                    Ok(res) => ToolCallOutcome::ok(json!(res)),
                    Err(e) => ToolCallOutcome::err(e.to_string()),
                }
            }
        }
        "transcribe" => {
            let Some(ffmpeg) = ctx.ffmpeg_path.as_deref() else {
                return ToolCallOutcome::err("FFmpeg is required to transcribe media.");
            };
            let Some(input) = str_arg(args, "input").map(Path::new) else {
                return ToolCallOutcome::err("'input' media path is required for transcribe");
            };
            if let Err(e) = ctx.validate_path(input) {
                return ToolCallOutcome::err(e);
            }
            let output = str_arg(args, "output").map(Path::new);
            if let Some(out) = output {
                if let Err(e) = ctx.validate_path(out) {
                    return ToolCallOutcome::err(e);
                }
            }
            let flag = |key: &str| args.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
            let opts = wandel_core::TranscribeOptions {
                model_id: str_arg(args, "modelId").map(String::from),
                language: str_arg(args, "language").map(String::from),
                translate_to_english: flag("translateToEnglish"),
                ..Default::default()
            };
            let result = wandel_core::transcribe_media(input, &opts, ffmpeg, &cancel, |_| {})
                .and_then(|res| {
                    if let Some(out) = output {
                        wandel_core::save_transcript_file(&res.cues, out, flag("timestamps"))?;
                    }
                    Ok(res)
                });
            match result {
                Ok(res) => {
                    let mut value = json!(res);
                    value["outputPath"] = json!(output);
                    ToolCallOutcome::ok(value)
                }
                Err(e) => ToolCallOutcome::err(e.to_string()),
            }
        }
        other => ToolCallOutcome::err(format!("Unknown wandel_tts action '{}'", other)),
    }
}

fn extract_step_outputs(payload: &Value) -> Vec<String> {
    if let Some(comp) = payload.get("completed").and_then(|v| v.as_array()) {
        let list: Vec<String> = comp
            .iter()
            .filter_map(|item| {
                item.get("outputPath")
                    .and_then(|v| v.as_str())
                    .map(String::from)
            })
            .collect();
        if !list.is_empty() {
            return list;
        }
    }
    for arr_key in ["files", "parts"] {
        if let Some(arr) = payload.get(arr_key).and_then(|v| v.as_array()) {
            let list: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            if !list.is_empty() {
                return list;
            }
        }
    }
    for single_key in ["output", "imagePath"] {
        if let Some(s) = payload.get(single_key).and_then(|v| v.as_str()) {
            return vec![s.to_string()];
        }
    }
    Vec::new()
}

fn resolve_placeholder(val: &Value, step_outputs: &[Vec<String>]) -> Value {
    let lookup = |token: &str| -> Option<&Vec<String>> {
        if token == "$prev" {
            step_outputs.last()
        } else if let Some(idx_s) = token.strip_prefix("$step.") {
            idx_s
                .parse::<usize>()
                .ok()
                .and_then(|i| step_outputs.get(i))
        } else {
            None
        }
    };

    match val {
        Value::String(s) => {
            if let Some(outs) = lookup(s) {
                if let Some(first) = outs.first() {
                    return Value::String(first.clone());
                }
            }
            val.clone()
        }
        Value::Array(arr) => {
            let mut expanded = Vec::new();
            for item in arr {
                if let Some(s) = item.as_str() {
                    if let Some(outs) = lookup(s) {
                        for o in outs {
                            expanded.push(Value::String(o.clone()));
                        }
                        continue;
                    }
                }
                expanded.push(resolve_placeholder(item, step_outputs));
            }
            Value::Array(expanded)
        }
        Value::Object(map) => {
            let mut next = serde_json::Map::new();
            for (k, v) in map {
                if k == "inputs" {
                    if let Some(s) = v.as_str() {
                        if let Some(outs) = lookup(s) {
                            next.insert(
                                k.clone(),
                                Value::Array(outs.iter().cloned().map(Value::String).collect()),
                            );
                            continue;
                        }
                    }
                }
                next.insert(k.clone(), resolve_placeholder(v, step_outputs));
            }
            Value::Object(next)
        }
        other => other.clone(),
    }
}

fn tool_pipeline(
    ctx: &McpContext,
    args: &Value,
    cancel: Arc<AtomicBool>,
    on_progress: &(dyn Fn(f64, f64, &str) + Send + Sync),
) -> ToolCallOutcome {
    let Some(steps) = args.get("steps").and_then(|v| v.as_array()) else {
        return ToolCallOutcome::err("'steps' must be a non-empty array");
    };
    if steps.is_empty() {
        return ToolCallOutcome::err("'steps' must contain at least one step");
    }

    let total = steps.len() as f64;
    let mut step_outputs: Vec<Vec<String>> = Vec::with_capacity(steps.len());
    let mut step_reports: Vec<Value> = Vec::with_capacity(steps.len());
    let t0 = std::time::Instant::now();
    let noop_progress = |_: f64, _: f64, _: &str| {};

    for (idx, step) in steps.iter().enumerate() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return ToolCallOutcome::err("Pipeline cancelled");
        }
        let Some(tool_name) = step.get("tool").and_then(|v| v.as_str()) else {
            return ToolCallOutcome::err(format!("Step {} missing 'tool'", idx));
        };
        if tool_name == "wandel_pipeline" {
            return ToolCallOutcome::err("Nested wandel_pipeline calls are not allowed");
        }
        let raw_args = step.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let resolved_args = resolve_placeholder(&raw_args, &step_outputs);

        let st = std::time::Instant::now();
        let outcome = execute_single_tool(
            ctx,
            tool_name,
            &resolved_args,
            Arc::clone(&cancel),
            &noop_progress,
        );
        let elapsed_ms = st.elapsed().as_millis() as u64;

        let outs = extract_step_outputs(&outcome.payload);
        step_reports.push(json!({
            "step": idx,
            "tool": tool_name,
            "durationMs": elapsed_ms,
            "isError": outcome.is_error,
            "outputs": outs,
            "result": outcome.payload
        }));

        if outcome.is_error {
            return ToolCallOutcome {
                payload: json!({
                    "failedAtStep": idx,
                    "totalDurationMs": t0.elapsed().as_millis() as u64,
                    "steps": step_reports
                }),
                is_error: true,
            };
        }

        step_outputs.push(outs);
        on_progress(
            (idx + 1) as f64,
            total,
            &format!("Completed step {}", idx + 1),
        );
    }

    let final_outputs = step_outputs.last().cloned().unwrap_or_default();
    ToolCallOutcome::ok(json!({
        "completedSteps": step_reports.len(),
        "totalDurationMs": t0.elapsed().as_millis() as u64,
        "finalOutputs": final_outputs,
        "steps": step_reports
    }))
}
