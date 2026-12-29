use crate::state::AppState;
use crate::watcher::WatchFolderInfo;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use wandel_core::{
    ColorSwatch, ComparisonOptions, ContactSheetOptions, ConversionSettings, DataUrlExport,
    DetailedMetadata, DuplicateGroup, FileMetadata, HardwareCapabilities, ImagePreview,
    ImageSettings, JobItem, PdfPageFit, Preset, ProgressEvent, ResponsiveSetResult,
    SpriteSheetResult, VideoSettings,
};

#[tauri::command]
pub async fn preview_image(
    path: String,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<ImagePreview, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_image_preview(&input, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_hardware_info(state: State<'_, AppState>) -> HardwareCapabilities {
    state.hardware.clone()
}

#[tauri::command]
pub fn get_preset_settings(preset: Preset) -> ConversionSettings {
    preset.to_settings()
}

#[tauri::command]
pub async fn inspect_paths(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<FileMetadata>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let ffprobe = state.ffprobe_path.clone();
    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();

    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::inspect_paths(&path_bufs, ffmpeg.as_deref(), ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_clipboard_image(
    bytes: Vec<u8>,
    ext: String,
    state: State<'_, AppState>,
) -> Result<Vec<FileMetadata>, String> {
    let clean_ext = match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tiff" => ext.to_ascii_lowercase(),
        _ => "png".to_string(),
    };
    let clip_dir = std::env::temp_dir().join("wandel-clipboard");
    std::fs::create_dir_all(&clip_dir).map_err(|e| e.to_string())?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file_path = clip_dir.join(format!("clipboard_{}.{}", ts, clean_ext));
    std::fs::write(&file_path, bytes).map_err(|e| e.to_string())?;

    let ffmpeg = state.ffmpeg_path.clone();
    let ffprobe = state.ffprobe_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::inspect_paths(&[file_path], ffmpeg.as_deref(), ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn start_wandel(
    jobs: Vec<JobItem>,
    settings: ConversionSettings,
    on_event: Channel<ProgressEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    {
        let mut guard = state.active_cancel.lock().map_err(|e| e.to_string())?;
        if let Some(prev) = guard.replace(Arc::clone(&cancel_flag)) {
            prev.store(true, Ordering::Relaxed);
        }
    }

    let hw = state.hardware.clone();
    let ffmpeg = state.ffmpeg_path.clone();

    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::run_batch(
            jobs,
            &settings,
            &hw,
            ffmpeg.as_deref(),
            cancel_flag,
            move |event| {
                let _ = on_event.send(event);
            },
        );
    })
    .await
    .map_err(|e| e.to_string())?;

    if let Ok(mut guard) = state.active_cancel.lock() {
        *guard = None;
    }

    Ok(())
}

#[tauri::command]
pub fn cancel_wandel(state: State<'_, AppState>) -> Result<(), String> {
    let guard = state.active_cancel.lock().map_err(|e| e.to_string())?;
    if let Some(flag) = guard.as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub fn list_watch_folders(state: State<'_, AppState>) -> Vec<WatchFolderInfo> {
    state.watch_manager.list()
}

#[tauri::command]
pub fn start_watch_folder(
    folder_path: String,
    settings: ConversionSettings,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<WatchFolderInfo, String> {
    state.watch_manager.start(
        PathBuf::from(folder_path),
        settings,
        state.hardware.clone(),
        state.ffmpeg_path.clone(),
        state.ffprobe_path.clone(),
        app_handle,
    )
}

#[tauri::command]
pub fn stop_watch_folder(folder_path: String, state: State<'_, AppState>) {
    state.watch_manager.stop(&PathBuf::from(folder_path));
}

#[tauri::command]
pub fn set_minimize_to_tray(enabled: bool, state: State<'_, AppState>) {
    state.minimize_to_tray.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub async fn merge_images_to_pdf(
    paths: Vec<String>,
    output_path: String,
    settings: ImageSettings,
    page_fit: PdfPageFit,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);

    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::merge_images_to_pdf(&inputs, &out, &settings, page_fit, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn capture_video_frame(
    path: String,
    timestamp_secs: f64,
    output_path: String,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;

    tauri::async_runtime::spawn_blocking(move || {
        let out = std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{:.3}", timestamp_secs.max(0.0)),
                "-i",
                &path,
                "-frames:v",
                "1",
                &output_path,
            ])
            .output()
            .map_err(|e| e.to_string())?;

        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        std::fs::metadata(&output_path)
            .map(|m| m.len())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn inspect_detailed_metadata(
    path: String,
    state: State<'_, AppState>,
) -> Result<DetailedMetadata, String> {
    let ffprobe = state.ffprobe_path.clone();
    let p = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::inspect_detailed_metadata(&p, ffprobe.as_deref())
            .ok_or_else(|| "Could not inspect file metadata".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn generate_icon_pack(
    path: String,
    output_dir: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_icon_pack(&input, &out, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_contact_sheet(
    paths: Vec<String>,
    output_path: String,
    options: ContactSheetOptions,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_contact_sheet(&inputs, &out, &options, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn merge_videos(
    paths: Vec<String>,
    output_path: String,
    settings: VideoSettings,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let hw = state.hardware.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::merge_videos(&inputs, &out, &settings, &hw, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn merge_pdfs(paths: Vec<String>, output_path: String) -> Result<u64, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::merge_pdfs(&inputs, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn split_pdf(
    path: String,
    page_range: String,
    output_path: String,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::split_pdf(&input, &page_range, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn find_duplicate_images(
    paths: Vec<String>,
    max_hamming: Option<u32>,
    state: State<'_, AppState>,
) -> Result<Vec<DuplicateGroup>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let threshold = max_hamming.unwrap_or(5);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::find_duplicate_images(&inputs, threshold, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn compress_pdf(
    path: String,
    output_path: String,
    dpi: u16,
    quality: u8,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::compress_pdf(&input, &out, dpi, quality)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_color_palette(
    path: String,
    count: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<ColorSwatch>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::extract_color_palette(&input, count.unwrap_or(6), ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn generate_qr_svg(
    content: String,
    dark_hex: String,
    light_hex: String,
) -> Result<String, String> {
    wandel_core::generate_qr_svg(&content, &dark_hex, &light_hex).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_qr_code(
    content: String,
    dark_hex: String,
    light_hex: String,
    size_px: u32,
    output_path: String,
) -> Result<u64, String> {
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::save_qr_code(&content, &dark_hex, &light_hex, size_px, &out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn merge_audio(
    paths: Vec<String>,
    output_path: String,
    settings: VideoSettings,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::merge_audio(&inputs, &out, &settings, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_image_data_url(
    path: String,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<DataUrlExport, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::export_image_data_url(&input, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_video_storyboard(
    path: String,
    output_path: String,
    frame_count: Option<u32>,
    columns: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_video_storyboard(
            &input,
            &out,
            frame_count.unwrap_or(9),
            columns.unwrap_or(3),
            &ffmpeg,
            ffprobe.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_responsive_set(
    path: String,
    output_dir: String,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<ResponsiveSetResult, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_responsive_set(&input, &out, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn rotate_pdf_pages(
    path: String,
    output_path: String,
    degrees: u16,
    page_spec: Option<String>,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::rotate_pdf_pages(&input, &out, degrees, page_spec.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reorder_pdf_pages(
    path: String,
    output_path: String,
    page_spec: String,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::reorder_pdf_pages(&input, &out, &page_spec)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_comparison_image(
    first_path: String,
    second_path: String,
    output_path: String,
    options: ComparisonOptions,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let p1 = PathBuf::from(first_path);
    let p2 = PathBuf::from(second_path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_comparison_image(&p1, &p2, &out, &options, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_video_frames(
    path: String,
    output_dir: String,
    fps: f32,
    format_ext: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::extract_video_frames(&input, &out, fps, &format_ext, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_audio_waveform(
    path: String,
    output_path: String,
    width: Option<u32>,
    height: Option<u32>,
    color_hex: Option<String>,
    bg_hex: Option<String>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let w = width.unwrap_or(1200);
    let h = height.unwrap_or(320);
    let color = color_hex.unwrap_or_else(|| "#6366f1".into());
    let bg = bg_hex.unwrap_or_else(|| "#18181b".into());
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_audio_waveform(&input, &out, w, h, &color, &bg, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_slideshow_video(
    paths: Vec<String>,
    output_path: String,
    secs_per_slide: f32,
    width: Option<u32>,
    height: Option<u32>,
    audio_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    let audio = audio_path.map(PathBuf::from);
    let w = width.unwrap_or(1920);
    let h = height.unwrap_or(1080);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_slideshow_video(
            &inputs,
            &out,
            secs_per_slide,
            w,
            h,
            audio.as_deref(),
            &ffmpeg,
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stamp_pdf_text(
    path: String,
    output_path: String,
    text: String,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::stamp_pdf_text(&input, &out, &text))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn split_image_grid(
    path: String,
    output_dir: String,
    cols: u32,
    rows: u32,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::split_image_grid(&input, &out, cols, rows, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn number_pdf_pages(
    path: String,
    output_path: String,
    format_template: String,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::number_pdf_pages(&input, &out, &format_template)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_sprite_sheet(
    paths: Vec<String>,
    output_path: String,
    padding_px: Option<u32>,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<SpriteSheetResult, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    let pad = padding_px.unwrap_or(4);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_sprite_sheet(&inputs, &out, pad, &settings, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_pdf_images(path: String, output_dir: String) -> Result<Vec<String>, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || wandel_core::extract_pdf_images(&input, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_podcast_video(
    audio_path: String,
    cover_image: String,
    output_path: String,
    width: Option<u32>,
    height: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let audio = PathBuf::from(audio_path);
    let cover = PathBuf::from(cover_image);
    let out = PathBuf::from(output_path);
    let w = width.unwrap_or(1280);
    let h = height.unwrap_or(720);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_podcast_video(&audio, &cover, &out, w, h, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn scrub_pdf_metadata(path: String, output_path: String) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::scrub_pdf_metadata(&input, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn split_media_segments(
    path: String,
    output_dir: String,
    segment_secs: f32,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::split_media_segments(&input, &out, segment_secs, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

fn resolve_headless_cli_binary() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "wandel.exe"
    } else {
        "wandel"
    };
    let current = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    let is_distinct_file = |p: &PathBuf| -> bool {
        if !p.is_file() {
            return false;
        }
        let cand = std::fs::canonicalize(p).ok();
        match (&current, &cand) {
            (Some(cur), Some(c)) => cur != c,
            _ => true,
        }
    };

    // 1. Sibling `wandel-cli` or `wandel` next to the desktop binary (if distinct from desktop GUI)
    let sidecar_name = if cfg!(windows) {
        "wandel-cli.exe"
    } else {
        "wandel-cli"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in [sidecar_name, exe_name] {
                let sibling = dir.join(name);
                if is_distinct_file(&sibling) {
                    return Some(sibling);
                }
            }
        }
    }

    // 2. Standard user & package-manager install directories
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home_dir = PathBuf::from(home);
        for rel in [
            [".local", "bin", exe_name],
            [".cargo", "bin", exe_name],
            ["scoop", "shims", exe_name],
        ] {
            let p = home_dir.join(rel[0]).join(rel[1]).join(rel[2]);
            if is_distinct_file(&p) {
                return Some(p);
            }
        }
    }

    #[cfg(unix)]
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let p = PathBuf::from(dir).join(exe_name);
        if is_distinct_file(&p) {
            return Some(p);
        }
    }

    // 3. Fallback to PATH (excluding the desktop GUI binary itself)
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join(exe_name);
            if is_distinct_file(&p) {
                return Some(p);
            }
        }
    }

    None
}

#[tauri::command]
pub fn get_mcp_status(state: State<'_, AppState>) -> serde_json::Value {
    let server = wandel_mcp::McpServer::new(state.ffmpeg_path.clone(), state.ffprobe_path.clone());
    let mut info = server.health_check();
    let resolved = resolve_headless_cli_binary();
    let cli_installed = resolved.is_some();
    let cli_command = resolved
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wandel".to_string());
    if let Some(obj) = info.as_object_mut() {
        obj.insert("cliCommand".into(), serde_json::Value::String(cli_command));
        obj.insert(
            "cliInstalled".into(),
            serde_json::Value::Bool(cli_installed),
        );
    }
    info
}

#[tauri::command]
pub async fn render_pdf_thumbnails(
    path: String,
    max_edge_px: Option<u32>,
) -> Result<Vec<wandel_core::PdfPageThumb>, String> {
    let input = PathBuf::from(path);
    let edge = max_edge_px.unwrap_or(240);
    tauri::async_runtime::spawn_blocking(move || wandel_core::render_pdf_thumbnails(&input, edge))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn organize_pdf_pages(
    path: String,
    output_path: String,
    plan: Vec<wandel_core::PdfPagePlan>,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::organize_pdf_pages(&input, &out, &plan)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_pipeline_recipe(
    recipe_json: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let recipe: serde_json::Value =
        serde_json::from_str(&recipe_json).map_err(|e| format!("Invalid recipe JSON: {}", e))?;
    let ffmpeg = state.ffmpeg_path.clone();
    let ffprobe = state.ffprobe_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let server = wandel_mcp::McpServer::new(ffmpeg, ffprobe);
        let (payload, is_err) = server.run_pipeline_recipe(&recipe);
        if is_err {
            Err(payload
                .get("error")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| payload.to_string()))
        } else {
            Ok(payload)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn export_pdf_text_file(
    path: String,
    output_path: String,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::export_pdf_text_file(&input, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_social_kit(
    path: String,
    output_dir: String,
    format: wandel_core::ImageFormat,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_social_kit(&input, &out, format, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn convert_pdf_dark_mode(
    path: String,
    output_path: String,
    dpi: Option<u16>,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::convert_pdf_dark_mode(&input, &out, d)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_video_poster(
    path: String,
    output_path: String,
    timestamp_secs: Option<f32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg binary not found".to_string())?;
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let ts = timestamp_secs.unwrap_or(1.0);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::extract_video_poster(&input, &out, ts, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_animated_gif(
    paths: Vec<String>,
    output_path: String,
    delay_ms: Option<u32>,
    max_width: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    let delay = delay_ms.unwrap_or(300);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_animated_gif(&inputs, &out, delay, max_width, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_gif_frames(
    path: String,
    output_dir: String,
    format: wandel_core::ImageFormat,
) -> Result<Vec<String>, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::extract_gif_frames(&input, &out, format)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_pdf_markdown_file(
    path: String,
    output_path: String,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::export_pdf_markdown_file(&input, &out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn convert_pdf_two_up(
    path: String,
    output_path: String,
    dpi: Option<u16>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    tauri::async_runtime::spawn_blocking(move || wandel_core::convert_pdf_two_up(&input, &out, d))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_booklet_pdf(
    path: String,
    output_path: String,
    dpi: Option<u16>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    tauri::async_runtime::spawn_blocking(move || wandel_core::create_booklet_pdf(&input, &out, d))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn normalize_pdf_pages(
    path: String,
    output_path: String,
    page_fit: wandel_core::PdfPageFit,
    dpi: Option<u16>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::normalize_pdf_pages(&input, &out, page_fit, d)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tile_pdf_poster(
    path: String,
    output_path: String,
    cols: u32,
    rows: u32,
    dpi: Option<u16>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::tile_pdf_poster(&input, &out, cols, rows, d)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stamp_pdf_header_footer(
    path: String,
    output_path: String,
    header: Option<String>,
    footer: Option<String>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::stamp_pdf_header_footer(&input, &out, header.as_deref(), footer.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn convert_pdf_grayscale(
    path: String,
    output_path: String,
    dpi: Option<u16>,
    quality: Option<u8>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    let q = quality.unwrap_or(80);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::convert_pdf_grayscale(&input, &out, d, q)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn bates_number_pdf(
    path: String,
    output_path: String,
    prefix: String,
    start_num: u64,
    digits: usize,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::bates_number_pdf(&input, &out, &prefix, start_num, digits)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stamp_pdf_image(
    path: String,
    logo_path: String,
    output_path: String,
    scale_percent: f32,
    position: wandel_core::WatermarkPosition,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let logo = PathBuf::from(logo_path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::stamp_pdf_image(&input, &logo, &out, scale_percent, position)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_pdf_margins(
    path: String,
    output_path: String,
    left_pt: f32,
    right_pt: f32,
    top_pt: f32,
    bottom_pt: f32,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::add_pdf_margins(&input, &out, left_pt, right_pt, top_pt, bottom_pt)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stamp_pdf_qr(
    path: String,
    output_path: String,
    content: String,
    size_pt: f32,
    position: wandel_core::WatermarkPosition,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::stamp_pdf_qr(&input, &out, &content, size_pt, position)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn strip_pdf_annotations(
    path: String,
    output_path: String,
) -> Result<(usize, usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::strip_pdf_annotations(&input, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn crop_pdf_box(
    path: String,
    output_path: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::crop_pdf_box(&input, &out, x, y, width, height)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn split_pdf_odd_even(
    path: String,
    odd_output_path: String,
    even_output_path: String,
) -> Result<(usize, usize, u64, u64), String> {
    let input = PathBuf::from(path);
    let odd_out = PathBuf::from(odd_output_path);
    let even_out = PathBuf::from(even_output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::split_pdf_odd_even(&input, &odd_out, &even_out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn duplicate_pdf_pages(
    path: String,
    output_path: String,
    copies: usize,
    collate: bool,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::duplicate_pdf_pages(&input, &out, copies, collate)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn split_pdf_chunks(
    path: String,
    output_dir: String,
    pages_per_chunk: usize,
) -> Result<Vec<String>, String> {
    let input = PathBuf::from(path);
    let out_dir = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::split_pdf_chunks(&input, &out_dir, pages_per_chunk).map(|files| {
            files
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn parse_subtitles_preview(
    path: String,
    offset_secs: Option<f32>,
) -> Result<Vec<wandel_core::SubtitleCue>, String> {
    let sub_path = PathBuf::from(path);
    let off = f64::from(offset_secs.unwrap_or(0.0));
    tauri::async_runtime::spawn_blocking(move || wandel_core::parse_subtitle_file(&sub_path, off))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_subtitles_file(
    cues: Vec<wandel_core::SubtitleCue>,
    output_path: String,
) -> Result<usize, String> {
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::save_subtitle_file(&cues, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn convert_pdf_four_up(
    path: String,
    output_path: String,
    dpi: Option<u16>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    tauri::async_runtime::spawn_blocking(move || wandel_core::convert_pdf_four_up(&input, &out, d))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn insert_blank_pdf_pages(
    path: String,
    output_path: String,
    after_every: Option<usize>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let step = after_every.unwrap_or(1);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::insert_blank_pdf_pages(&input, &out, step)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn generate_subtitles_from_script(
    script: String,
    duration_secs: f64,
    max_chars: Option<usize>,
) -> Vec<wandel_core::SubtitleCue> {
    wandel_core::generate_srt_from_text(&script, duration_secs, max_chars.unwrap_or(32))
}

#[tauri::command]
pub fn wrap_subtitles_cues(
    cues: Vec<wandel_core::SubtitleCue>,
    max_chars: Option<usize>,
) -> Vec<wandel_core::SubtitleCue> {
    wandel_core::wrap_subtitle_cues(&cues, max_chars.unwrap_or(32))
}

#[tauri::command]
pub async fn add_pdf_cover_page(
    path: String,
    output_path: String,
    title: String,
    subtitle: Option<String>,
    author: Option<String>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::add_pdf_cover_page(
            &input,
            &out,
            &title,
            subtitle.as_deref(),
            author.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_styled_qr_svg(
    content: String,
    options: wandel_core::QrOptions,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_styled_qr_svg(&content, &options)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_styled_qr(
    content: String,
    options: wandel_core::QrOptions,
    size_px: u32,
    output_path: String,
) -> Result<u64, String> {
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::save_styled_qr(&content, &options, size_px, &out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn decode_qr_codes(path: String) -> Result<Vec<wandel_core::DecodedQr>, String> {
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::decode_qr_codes(&input))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_qr_batch(
    entries: Vec<(String, String)>,
    options: wandel_core::QrOptions,
    size_px: u32,
    format: String,
    output_dir: String,
) -> Result<Vec<String>, String> {
    let out_dir = PathBuf::from(output_dir);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_qr_batch(&entries, &options, size_px, &format, &out_dir).map(
            |files| {
                files
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect()
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_qr_sheet_pdf(
    entries: Vec<(String, String)>,
    options: wandel_core::QrOptions,
    cols: usize,
    rows: usize,
    output_path: String,
) -> Result<(usize, u64), String> {
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_qr_sheet_pdf(&entries, &options, cols, rows, &out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_comparison_video(
    first_path: String,
    second_path: String,
    output_path: String,
    vertical: bool,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let p1 = PathBuf::from(first_path);
    let p2 = PathBuf::from(second_path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_comparison_video(&p1, &p2, &out, vertical, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn convert_pdf_to_long_image(
    path: String,
    output_path: String,
    dpi: Option<u16>,
    gap_px: Option<u32>,
) -> Result<(usize, u32, u32, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    let g = gap_px.unwrap_or(16);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::convert_pdf_to_long_image(&input, &out, d, g)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stitch_images(
    paths: Vec<String>,
    output_path: String,
    vertical: bool,
    gap_px: Option<u32>,
    bg_hex: Option<String>,
    settings: ImageSettings,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    let gap = gap_px.unwrap_or(0);
    let bg = bg_hex.unwrap_or_else(|| "#ffffff".into());
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::stitch_images(
            &inputs,
            &out,
            vertical,
            gap,
            &bg,
            &settings,
            ffmpeg.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_pdf_metadata(
    path: String,
    output_path: String,
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
    keywords: Option<String>,
) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::set_pdf_metadata(
            &input,
            &out,
            title.as_deref(),
            author.as_deref(),
            subject.as_deref(),
            keywords.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_blank_pdf_pages(
    path: String,
    output_path: String,
    white_threshold: Option<f32>,
) -> Result<(usize, usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let thresh = white_threshold.unwrap_or(0.995);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::remove_blank_pdf_pages(&input, &out, thresh)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_pixel_diff(
    first_path: String,
    second_path: String,
    output_path: String,
    threshold: Option<u8>,
    state: State<'_, AppState>,
) -> Result<wandel_core::PixelDiffResult, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let p1 = PathBuf::from(first_path);
    let p2 = PathBuf::from(second_path);
    let out = PathBuf::from(output_path);
    let thresh = threshold.unwrap_or(10);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_pixel_diff(&p1, &p2, &out, thresh, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn interleave_pdfs(
    odd_path: String,
    even_path: String,
    reverse_even: bool,
    output_path: String,
) -> Result<(usize, u64), String> {
    let p_odd = PathBuf::from(odd_path);
    let p_even = PathBuf::from(even_path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::interleave_pdfs(&p_odd, &p_even, reverse_even, &out)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn crop_pdf_margins(
    path: String,
    output_path: String,
    margin_pt: Option<f32>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let pad = margin_pt.unwrap_or(18.0);
    tauri::async_runtime::spawn_blocking(move || wandel_core::crop_pdf_margins(&input, &out, pad))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_filter_thumbnails(
    path: String,
    max_edge_px: Option<u32>,
    state: State<'_, AppState>,
) -> Result<Vec<wandel_core::FilterPreviewThumb>, String> {
    let ffmpeg = state.ffmpeg_path.clone();
    let input = PathBuf::from(path);
    let edge = max_edge_px.unwrap_or(140);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_filter_previews(&input, edge, ffmpeg.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_pip_video(
    main_path: String,
    overlay_path: String,
    output_path: String,
    position: Option<wandel_core::WatermarkPosition>,
    scale_percent: Option<f32>,
    margin_px: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let main = PathBuf::from(main_path);
    let overlay = PathBuf::from(overlay_path);
    let out = PathBuf::from(output_path);
    let pos = position.unwrap_or(wandel_core::WatermarkPosition::BottomRight);
    let scale = scale_percent.unwrap_or(28.0);
    let margin = margin_px.unwrap_or(24);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_pip_video(&main, &overlay, &out, pos, scale, margin, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn scan_pdf_qr_codes(
    path: String,
    dpi: Option<u16>,
) -> Result<Vec<wandel_core::PdfQrHit>, String> {
    let input = PathBuf::from(path);
    let d = dpi.unwrap_or(180);
    tauri::async_runtime::spawn_blocking(move || wandel_core::scan_pdf_qr_codes(&input, d))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_video_grid(
    paths: Vec<String>,
    output_path: String,
    tile_width: Option<u32>,
    tile_height: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    let tw = tile_width.unwrap_or(640);
    let th = tile_height.unwrap_or(360);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_video_grid(&inputs, &out, tw, th, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn compare_pdfs(
    first_path: String,
    second_path: String,
    output_path: String,
    dpi: Option<u16>,
    threshold: Option<u8>,
) -> Result<wandel_core::PdfDiffResult, String> {
    let p1 = PathBuf::from(first_path);
    let p2 = PathBuf::from(second_path);
    let out = PathBuf::from(output_path);
    let d = dpi.unwrap_or(150);
    let thresh = threshold.unwrap_or(12);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::compare_pdfs(&p1, &p2, &out, d, thresh)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_crossfade_video(
    paths: Vec<String>,
    output_path: String,
    transition: Option<String>,
    duration_secs: Option<f32>,
    width: Option<u32>,
    height: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    let tr = transition.unwrap_or_else(|| "fade".into());
    let dur = duration_secs.unwrap_or(0.75);
    let w = width.unwrap_or(1280);
    let h = height.unwrap_or(720);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_crossfade_video(
            &inputs,
            &out,
            &tr,
            dur,
            w,
            h,
            &ffmpeg,
            ffprobe.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn redact_pdf_boxes(
    path: String,
    output_path: String,
    boxes: Vec<wandel_core::NormalizedCrop>,
    pages_spec: Option<String>,
    dpi: Option<u16>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    let pages = pages_spec.unwrap_or_default();
    let d = dpi.unwrap_or(180);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::redact_pdf_boxes(&input, &out, &boxes, &pages, d)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn read_audio_tags_batch(
    paths: Vec<String>,
) -> Result<Vec<wandel_core::AudioTagInfo>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || wandel_core::read_audio_tags_batch(&inputs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn write_audio_tags_batch(
    paths: Vec<String>,
    patch: wandel_core::AudioTagPatch,
    auto_number: Option<wandel_core::AutoNumberOptions>,
) -> Result<wandel_core::BatchTagWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::write_audio_tags_batch(&inputs, &patch, auto_number.as_ref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_tags_from_filenames(
    paths: Vec<String>,
    pattern: String,
) -> Result<Vec<wandel_core::TagFromFilenamePreview>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::preview_tags_from_filenames(&inputs, &pattern)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_tags_from_filenames(
    paths: Vec<String>,
    pattern: String,
) -> Result<wandel_core::BatchTagWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::apply_tags_from_filenames(&inputs, &pattern)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_rename_from_tags(
    paths: Vec<String>,
    pattern: String,
) -> Result<Vec<wandel_core::RenameFromTagsPreview>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::preview_rename_from_tags(&inputs, &pattern)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_rename_from_tags(
    paths: Vec<String>,
    pattern: String,
) -> Result<Vec<(String, String)>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let pairs = tauri::async_runtime::spawn_blocking(move || {
        wandel_core::apply_rename_from_tags(&inputs, &pattern)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(pairs
        .into_iter()
        .map(|(o, n)| {
            (
                o.to_string_lossy().into_owned(),
                n.to_string_lossy().into_owned(),
            )
        })
        .collect())
}

#[tauri::command]
pub async fn extract_audio_cover(path: String, output_path: String) -> Result<u64, String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::extract_audio_cover(&input, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn strip_audio_tags_batch(
    paths: Vec<String>,
) -> Result<wandel_core::BatchTagWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || wandel_core::strip_audio_tags_batch(&inputs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_audio_tags_csv(
    paths: Vec<String>,
    output_path: String,
) -> Result<(usize, u64), String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::export_audio_tags_csv(&inputs, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_audio_tags_csv(
    csv_path: String,
) -> Result<wandel_core::BatchTagWriteResult, String> {
    let csv = PathBuf::from(csv_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::import_audio_tags_csv(&csv))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_title_card_video(
    title: String,
    subtitle: Option<String>,
    bg_hex: Option<String>,
    accent_hex: Option<String>,
    duration_secs: Option<f32>,
    width: Option<u32>,
    height: Option<u32>,
    output_path: String,
    state: State<'_, AppState>,
) -> Result<u64, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let bg = bg_hex.unwrap_or_else(|| "#0f172a".into());
    let accent = accent_hex.unwrap_or_else(|| "#6366f1".into());
    let dur = duration_secs.unwrap_or(3.5);
    let w = width.unwrap_or(1280);
    let h = height.unwrap_or(720);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::create_title_card_video(
            &title,
            subtitle.as_deref(),
            &bg,
            &accent,
            dur,
            w,
            h,
            &out,
            &ffmpeg,
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_pdf_links(path: String) -> Result<Vec<wandel_core::PdfLinkHit>, String> {
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::extract_pdf_links(&input))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn read_image_meta_batch(
    paths: Vec<String>,
) -> Result<Vec<wandel_core::ImageMetaInfo>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || wandel_core::read_image_meta_batch(&inputs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn write_image_meta_batch(
    paths: Vec<String>,
    patch: wandel_core::ImageMetaPatch,
) -> Result<wandel_core::BatchMetaWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::write_image_meta_batch(&inputs, &patch)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn strip_image_gps_batch(
    paths: Vec<String>,
) -> Result<wandel_core::BatchMetaWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || wandel_core::strip_image_gps_batch(&inputs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn strip_image_meta_batch(
    paths: Vec<String>,
) -> Result<wandel_core::BatchMetaWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || wandel_core::strip_image_meta_batch(&inputs))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_image_meta_csv(
    paths: Vec<String>,
    output_path: String,
) -> Result<(usize, u64), String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::export_image_meta_csv(&inputs, &out))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_image_meta_csv(
    csv_path: String,
) -> Result<wandel_core::BatchMetaWriteResult, String> {
    let csv = PathBuf::from(csv_path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::import_image_meta_csv(&csv))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn auto_detect_ai_image_meta_batch(
    paths: Vec<String>,
) -> Result<wandel_core::BatchMetaWriteResult, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::auto_detect_and_apply_ai_meta_batch(&inputs)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_rename_images_from_meta(
    paths: Vec<String>,
    pattern: String,
) -> Result<Vec<wandel_core::ImageRenamePreview>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::preview_rename_images_from_meta(&inputs, &pattern)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_rename_images_from_meta(
    paths: Vec<String>,
    pattern: String,
) -> Result<Vec<(String, String)>, String> {
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let pairs = tauri::async_runtime::spawn_blocking(move || {
        wandel_core::apply_rename_images_from_meta(&inputs, &pattern)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(pairs
        .into_iter()
        .map(|(o, n)| {
            (
                o.to_string_lossy().into_owned(),
                n.to_string_lossy().into_owned(),
            )
        })
        .collect())
}

#[tauri::command]
pub async fn read_video_meta_batch(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<Vec<wandel_core::VideoMetaInfo>, String> {
    let ffprobe = state
        .ffprobe_path
        .clone()
        .ok_or_else(|| "ffprobe not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::read_video_meta_batch(&inputs, &ffprobe)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn write_video_meta_batch(
    paths: Vec<String>,
    patch: wandel_core::VideoMetaPatch,
    state: State<'_, AppState>,
) -> Result<wandel_core::BatchVideoMetaResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state
        .ffprobe_path
        .clone()
        .ok_or_else(|| "ffprobe not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::write_video_meta_batch(&inputs, &patch, &ffmpeg, &ffprobe)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn strip_video_meta_batch(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<wandel_core::BatchVideoMetaResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::strip_video_meta_batch(&inputs, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_video_meta_csv(
    paths: Vec<String>,
    output_path: String,
    state: State<'_, AppState>,
) -> Result<(usize, u64), String> {
    let ffprobe = state
        .ffprobe_path
        .clone()
        .ok_or_else(|| "ffprobe not found".to_string())?;
    let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::export_video_meta_csv(&inputs, &out, &ffprobe)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_video_meta_csv(
    csv_path: String,
    state: State<'_, AppState>,
) -> Result<wandel_core::BatchVideoMetaResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state
        .ffprobe_path
        .clone()
        .ok_or_else(|| "ffprobe not found".to_string())?;
    let csv = PathBuf::from(csv_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::import_video_meta_csv(&csv, &ffmpeg, &ffprobe)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_pdf_bookmarks(path: String) -> Result<Vec<wandel_core::PdfBookmark>, String> {
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || wandel_core::extract_pdf_bookmarks(&input))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_pdf_bookmarks(
    path: String,
    output_path: String,
    bookmarks: Vec<wandel_core::PdfBookmark>,
) -> Result<(usize, u64), String> {
    let input = PathBuf::from(path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::set_pdf_bookmarks(&input, &out, &bookmarks)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_video_frame_fx(
    path: String,
    timestamp_secs: f64,
    settings: wandel_core::VideoSettings,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let input = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::preview_video_frame_fx_data_url(&input, timestamp_secs, &settings, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineProgressEvent {
    pub percent: f32,
    pub stage: String,
}

#[tauri::command]
pub fn list_video_transitions() -> Vec<wandel_core::TransitionInfo> {
    wandel_core::list_video_transitions()
}

#[tauri::command]
pub async fn extract_clip_audio(
    video_path: String,
    output_audio_path: String,
    state: State<'_, AppState>,
) -> Result<(f64, u64), String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let inp = PathBuf::from(video_path);
    let out = PathBuf::from(output_audio_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::extract_clip_audio(&inp, &out, &ffmpeg, ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn generate_clip_filmstrip(
    video_path: String,
    frames: Option<u32>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let inp = PathBuf::from(video_path);
    let cnt = frames.unwrap_or(6);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::generate_clip_filmstrip(&inp, cnt, &ffmpeg, ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn render_timeline_project(
    project: wandel_core::TimelineProject,
    output_path: String,
    on_progress: Channel<TimelineProgressEvent>,
    state: State<'_, AppState>,
) -> Result<wandel_core::TimelineRenderResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let hw = state.hardware.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = state.active_cancel.lock() {
        *guard = Some(Arc::clone(&cancel));
    }
    let out = PathBuf::from(output_path);
    let res = tauri::async_runtime::spawn_blocking(move || {
        wandel_core::render_timeline_project(
            &project,
            &out,
            &hw,
            &ffmpeg,
            ffprobe.as_deref(),
            &cancel,
            |percent, stage| {
                let _ = on_progress.send(TimelineProgressEvent {
                    percent,
                    stage: stage.to_string(),
                });
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());
    if let Ok(mut guard) = state.active_cancel.lock() {
        *guard = None;
    }
    res
}

#[tauri::command]
pub fn cancel_timeline_render(state: State<'_, AppState>) {
    if let Ok(guard) = state.active_cancel.lock() {
        if let Some(flag) = guard.as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
pub async fn detach_clip_audio_inline(
    video_path: String,
    state: State<'_, AppState>,
) -> Result<wandel_core::DetachedAudioResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let inp = PathBuf::from(video_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::detach_clip_audio_cached(&inp, &ffmpeg, ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_audio_peaks(
    media_path: String,
    bins: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<f32>, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not found".to_string())?;
    let inp = PathBuf::from(media_path);
    let count = bins.unwrap_or(80);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::extract_audio_peaks(&inp, count, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_timeline_project_file(
    path: String,
    project: wandel_core::TimelineProject,
) -> Result<u64, String> {
    let json = serde_json::to_string_pretty(&project).map_err(|e| e.to_string())?;
    let out = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || -> std::io::Result<u64> {
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&out, json.as_bytes())?;
        Ok(json.len() as u64)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn load_timeline_project_file(
    path: String,
) -> Result<wandel_core::TimelineProject, String> {
    let inp = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || -> Result<wandel_core::TimelineProject, String> {
        let raw = std::fs::read_to_string(&inp).map_err(|e| e.to_string())?;
        serde_json::from_str(&raw).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn capture_freeze_frame_inline(
    state: State<'_, AppState>,
    video_path: String,
    time_secs: f64,
) -> Result<String, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not available".to_string())?;
    let inp = PathBuf::from(video_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::capture_freeze_frame_cached(&inp, time_secs, &ffmpeg)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn combine_audio_tracks_inline(
    state: State<'_, AppState>,
    tracks: Vec<wandel_core::TimelineAudioTrack>,
) -> Result<wandel_core::DetachedAudioResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not available".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::combine_audio_tracks_cached(&tracks, &ffmpeg, ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tts_list_voices() -> Result<Vec<wandel_core::TtsVoiceInfo>, String> {
    tauri::async_runtime::spawn_blocking(wandel_core::list_all_tts_voices)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ai_list_models(
    category: Option<wandel_core::AiModelCategory>,
    refresh_remote: Option<bool>,
    base_url: Option<String>,
) -> Result<Vec<wandel_core::AiModelStatus>, String> {
    let refresh = refresh_remote.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::list_ai_models_with_base(category, refresh, base_url.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ai_download_model(
    model_id: String,
    base_url: Option<String>,
    on_progress: Channel<wandel_core::ModelDownloadProgress>,
    state: State<'_, AppState>,
) -> Result<wandel_core::AiModelStatus, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = state.active_model_cancel.lock() {
        *guard = Some(cancel.clone());
    }
    let cancel_clone = cancel.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        wandel_core::download_ai_model_with_base(
            &model_id,
            base_url.as_deref(),
            &cancel_clone,
            |ev| {
                let _ = on_progress.send(ev);
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());
    if let Ok(mut guard) = state.active_model_cancel.lock() {
        *guard = None;
    }
    res
}

#[tauri::command]
pub fn ai_cancel_download(state: State<'_, AppState>) {
    if let Ok(guard) = state.active_model_cancel.lock() {
        if let Some(flag) = guard.as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
pub async fn ai_delete_model(model_id: String) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || wandel_core::delete_ai_model(&model_id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tts_synthesize(
    options: wandel_core::TtsOptions,
    output_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<wandel_core::TtsResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not available".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let out = match output_path.filter(|p| !p.trim().is_empty()) {
        Some(p) => PathBuf::from(p),
        None => {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            std::env::temp_dir().join(format!("wandel_tts_{}.{}", ts, options.format.ext()))
        }
    };
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::synthesize_tts(&options, &out, &ffmpeg, ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tts_pdf_to_audiobook(
    pdf_path: String,
    options: wandel_core::TtsOptions,
    output_path: String,
    state: State<'_, AppState>,
) -> Result<wandel_core::TtsResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not available".to_string())?;
    let ffprobe = state.ffprobe_path.clone();
    let inp = PathBuf::from(pdf_path);
    let out = PathBuf::from(output_path);
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::pdf_to_audiobook(&inp, options, &out, &ffmpeg, ffprobe.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tts_read_script_file(path: String) -> Result<String, String> {
    let inp = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let ext = inp
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if ext == "pdf" {
            let pages = wandel_core::extract_pdf_text(&inp).map_err(|e| e.to_string())?;
            Ok(pages
                .into_iter()
                .map(|(_, t)| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n"))
        } else {
            std::fs::read_to_string(&inp).map_err(|e| e.to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn transcribe_media(
    path: String,
    options: wandel_core::TranscribeOptions,
    on_progress: Channel<wandel_core::TranscribeProgress>,
    state: State<'_, AppState>,
) -> Result<wandel_core::TranscriptResult, String> {
    let ffmpeg = state
        .ffmpeg_path
        .clone()
        .ok_or_else(|| "FFmpeg not available".to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = state.active_transcribe_cancel.lock() {
        *guard = Some(cancel.clone());
    }
    let res = tauri::async_runtime::spawn_blocking(move || {
        wandel_core::transcribe_media(&PathBuf::from(path), &options, &ffmpeg, &cancel, |ev| {
            let _ = on_progress.send(ev);
        })
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()));
    if let Ok(mut guard) = state.active_transcribe_cancel.lock() {
        *guard = None;
    }
    res
}

#[tauri::command]
pub fn cancel_transcription(state: State<'_, AppState>) {
    if let Ok(guard) = state.active_transcribe_cancel.lock() {
        if let Some(flag) = guard.as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[tauri::command]
pub async fn save_transcript_file(
    cues: Vec<wandel_core::SubtitleCue>,
    output_path: String,
    timestamps: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        wandel_core::save_transcript_file(&cues, &PathBuf::from(output_path), timestamps)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
