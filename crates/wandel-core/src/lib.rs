//! Wandel Core: High-performance, cross-platform image and video conversion engine.

pub mod audio_tags;
pub mod error;
pub mod formats;
pub mod image_engine;
pub mod image_meta;
pub mod inspect;
pub mod naming;
pub mod pdf_engine;
pub mod scheduler;
pub mod settings;
pub mod transcribe_engine;
pub mod tts_engine;
pub mod video_editor;
pub mod video_engine;
pub mod video_meta;

pub use audio_tags::{
    apply_rename_from_tags, apply_tags_from_filenames, export_audio_tags_csv, extract_audio_cover,
    import_audio_tags_csv, preview_rename_from_tags, preview_tags_from_filenames, read_audio_tags,
    read_audio_tags_batch, strip_audio_tags_batch, write_audio_tags_batch, AudioTagInfo,
    AudioTagPatch, AutoNumberOptions, BatchTagWriteResult, CoverPatch, FieldPatch,
    RenameFromTagsPreview, TagFromFilenamePreview, TagTextTransform,
};
pub use error::{Result, WandelError};
pub use formats::{AudioFormat, FileMetadata, ImageFormat, MediaKind, VideoFormat, VideoTarget};
pub use image_engine::{
    create_animated_gif, create_comparison_image, create_contact_sheet, create_pixel_diff,
    create_sprite_sheet, decode_qr_codes, export_image_data_url, extract_color_palette,
    extract_gif_frames, find_duplicate_images, format_srt, format_vtt, generate_filter_previews,
    generate_icon_pack, generate_image_preview, generate_lqip, generate_qr_batch,
    generate_qr_sheet_pdf, generate_qr_svg, generate_responsive_set, generate_social_kit,
    generate_srt_from_text, generate_styled_qr_svg, parse_subtitle_file, render_lower_third_png,
    render_subtitle_cue_png, render_text_watermark_png, render_title_card_png,
    render_video_caption_png, save_qr_code, save_styled_qr, save_subtitle_file, split_image_grid,
    stitch_images, wrap_subtitle_cues, ColorSwatch, ComparisonOptions, DataUrlExport,
    DuplicateGroup, FilterPreviewThumb, ImagePreview, PixelDiffResult, ResponsiveSetResult,
    SpriteSheetResult, SubtitleCue,
};
pub use image_meta::{
    apply_rename_images_from_meta, auto_detect_and_apply_ai_meta_batch, export_image_meta_csv,
    extract_png_ai_params, import_image_meta_csv, preview_rename_images_from_meta, read_image_meta,
    read_image_meta_batch, strip_image_gps_batch, strip_image_meta_batch, write_image_meta_batch,
    BatchMetaWriteResult, DetectedAiParams, DigitalSourceType, ImageMetaInfo, ImageMetaPatch,
    ImageRenamePreview,
};
pub use inspect::{inspect_detailed_metadata, inspect_paths, DetailedMetadata, MetadataEntry};
pub use pdf_engine::{
    add_pdf_cover_page, add_pdf_margins, bates_number_pdf, compare_pdfs, compress_pdf,
    convert_pdf_dark_mode, convert_pdf_four_up, convert_pdf_grayscale, convert_pdf_to_images,
    convert_pdf_to_long_image, convert_pdf_two_up, create_booklet_pdf, crop_pdf_box,
    crop_pdf_margins, duplicate_pdf_pages, export_pdf_markdown_file, export_pdf_text_file,
    extract_pdf_bookmarks, extract_pdf_images, extract_pdf_links, extract_pdf_text,
    insert_blank_pdf_pages, inspect_pdf, interleave_pdfs, merge_images_to_pdf, merge_pdfs,
    normalize_pdf_pages, number_pdf_pages, organize_pdf_pages, redact_pdf_boxes,
    remove_blank_pdf_pages, render_pdf_thumbnails, reorder_pdf_pages, rotate_pdf_pages,
    scan_pdf_qr_codes, scrub_pdf_metadata, search_pdf_text, set_pdf_bookmarks, set_pdf_metadata,
    split_pdf, split_pdf_chunks, split_pdf_odd_even, stamp_pdf_header_footer, stamp_pdf_image,
    stamp_pdf_qr, stamp_pdf_text, strip_pdf_annotations, tile_pdf_poster, PdfBookmark, PdfPagePlan,
    PdfPageThumb, PdfSearchMatch,
};
pub use scheduler::{bundle_files_to_zip, run_batch, JobItem, ProgressEvent};
pub use settings::{
    AspectCrop, AudioEqPreset, ChannelSwapMode, ContactSheetOptions, ConversionSettings,
    CustomMetadataTag, DecodedQr, FrameGradient, FrameStyle, ImageFilterPreset, ImageSettings,
    LowerThirdSettings, MediaBrandingSettings, NormalizedCrop, OutputSettings, PdfDiffPage,
    PdfDiffResult, PdfLinkHit, PdfPageFit, PdfQrHit, PdfSettings, Preset, QrErrorCorrection,
    QrEyeStyle, QrModuleStyle, QrOptions, QrOverlaySettings, ResizeMode, SubtitlePosition,
    SubtitleStyle, TextWatermarkSettings, VideoAspectReframe, VideoColorFilter, VideoPlaybackMode,
    VideoSettings, WatermarkPosition, WatermarkSettings,
};
pub use transcribe_engine::{
    cues_to_transcript_text, save_transcript_file, split_transcript_cues, transcribe_media, TranscribeOptions,
    TranscribeProgress, TranscriptResult, WHISPER_LANGUAGES,
};
pub use tts_engine::{
    ai_models_dir, builtin_ai_model_catalog, builtin_ai_model_catalog_with_base,
    compute_file_sha256, delete_ai_model, download_ai_model, download_ai_model_with_base,
    ensure_kokoro_runtime, ensure_piper_runtime, fetch_ai_model_catalog,
    fetch_ai_model_catalog_with_base, find_kokoro_binary, find_piper_binary, kokoro_model_dir,
    kokoro_runtime_dir, list_ai_models, list_ai_models_with_base, list_all_tts_voices,
    list_system_tts_voices, pdf_to_audiobook, piper_runtime_dir, resolve_models_base_url,
    synthesize_tts, verify_file_sha256, AiModelCategory, AiModelFileSpec, AiModelSpec,
    AiModelStatus, ModelDownloadProgress, TtsAudioFormat, TtsEngineKind, TtsOptions, TtsResult,
    TtsVoiceInfo, WANDEL_MODELS_BASE_URL,
};
pub use video_editor::{
    capture_freeze_frame_cached, combine_audio_tracks_cached, detach_clip_audio_cached,
    extract_audio_peaks, extract_clip_audio, generate_clip_filmstrip, list_video_transitions,
    render_timeline_project, validate_timeline_project, ClipKind, DetachedAudioResult, ExportCodec,
    ExportQuality, KenBurnsPreset, TimelineAudioTrack, TimelineClip, TimelineMediaOverlay,
    TimelineOverlay, TimelineProject, TimelineRenderResult, TimelineTransition, TransitionInfo,
};
pub use video_engine::{
    create_audio_waveform, create_comparison_video, create_crossfade_video, create_pip_video,
    create_podcast_video, create_slideshow_video, create_title_card_video, create_video_grid,
    create_video_storyboard, extract_video_frames, extract_video_poster, merge_audio, merge_videos,
    preview_video_frame_fx, preview_video_frame_fx_data_url, probe_hardware, split_media_segments,
    HardwareCapabilities,
};
pub use video_meta::{
    export_video_meta_csv, format_youtube_chapters, import_video_meta_csv, parse_youtube_chapters,
    read_video_meta, read_video_meta_batch, strip_video_meta_batch, write_video_meta_batch,
    BatchVideoMetaResult, VideoChapter, VideoMetaInfo, VideoMetaPatch,
};
