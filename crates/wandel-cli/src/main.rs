use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use wandel_core::{
    compress_pdf, create_audio_waveform, create_comparison_image, create_contact_sheet,
    create_podcast_video, create_slideshow_video, create_sprite_sheet, create_video_storyboard,
    export_image_data_url, extract_color_palette, extract_pdf_images, extract_video_frames,
    find_duplicate_images, generate_icon_pack, generate_responsive_set, inspect_detailed_metadata,
    inspect_paths, merge_audio, merge_images_to_pdf, merge_pdfs, merge_videos, number_pdf_pages,
    probe_hardware, reorder_pdf_pages, rotate_pdf_pages, run_batch, scrub_pdf_metadata,
    split_image_grid, split_media_segments, stamp_pdf_text, AspectCrop, AudioFormat,
    ComparisonOptions, ContactSheetOptions, ConversionSettings, ImageFilterPreset, ImageFormat,
    ImageSettings, JobItem, OutputSettings, PdfPageFit, Preset, ProgressEvent, ResizeMode,
    VideoAspectReframe, VideoFormat, VideoSettings, VideoTarget,
};

#[derive(Parser)]
#[command(
    name = "wandel",
    version,
    about = "Wandel: Fast, parallel image, video, audio & PDF converter"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
enum Commands {
    /// Convert single files, multiple files, or entire folders in parallel
    Convert {
        /// Input files or folders
        #[arg(required = true)]
        inputs: Vec<PathBuf>,

        /// Target format (e.g. webp, jpg, png, avif, mp4, h265, webm, mov, mkv, gif, mp3, wav, aac, flac)
        #[arg(short = 't', long)]
        to: Option<String>,

        /// Quick preset (web, high, small)
        #[arg(short = 'p', long)]
        preset: Option<String>,

        /// Quality 1-100
        #[arg(short = 'q', long)]
        quality: Option<u8>,

        /// Enable lossless compression (for PNG/WebP/JXL)
        #[arg(long)]
        lossless: bool,

        /// Maximum output width in pixels
        #[arg(long)]
        max_width: Option<u32>,

        /// Maximum output height in pixels
        #[arg(long)]
        max_height: Option<u32>,

        /// Scale by percentage (e.g. 50 for 50%)
        #[arg(long)]
        percent: Option<f32>,

        /// Output directory (defaults to same folder as each source file)
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,

        /// Optional filename suffix (e.g. _min)
        #[arg(long, default_value = "")]
        suffix: String,

        /// Overwrite existing output files
        #[arg(long)]
        overwrite: bool,

        /// Keep EXIF / container metadata instead of stripping it
        #[arg(long)]
        keep_metadata: bool,

        /// Disable GPU hardware acceleration for video
        #[arg(long)]
        no_hw: bool,

        /// Limit CPU worker threads (defaults to all cores)
        #[arg(long)]
        threads: Option<usize>,

        /// Target max image file size in KB
        #[arg(long)]
        target_kb: Option<u32>,

        /// Target max video file size in MB
        #[arg(long)]
        target_mb: Option<f32>,

        /// Rotate images clockwise (90, 180, 270)
        #[arg(long, default_value_t = 0)]
        rotate: u16,

        /// Flip images horizontally
        #[arg(long)]
        flip_h: bool,

        /// Flip images vertically
        #[arg(long)]
        flip_v: bool,

        /// Center-crop images to aspect ratio (1:1, 16:9, 9:16, 4:3, 3:2)
        #[arg(long)]
        crop: Option<String>,

        /// Mute / remove audio track from videos
        #[arg(long)]
        mute: bool,

        /// Cap video frame rate (FPS)
        #[arg(long)]
        fps: Option<u8>,

        /// Trim video start time in seconds
        #[arg(long)]
        trim_start: Option<f64>,

        /// Trim video end time in seconds
        #[arg(long)]
        trim_end: Option<f64>,

        /// Move original files to OS Trash after successful conversion
        #[arg(long)]
        trash_originals: bool,

        /// Auto-trim excess transparent or solid-color image borders
        #[arg(long)]
        auto_trim: bool,

        /// Per-channel tolerance (0-64) for --auto-trim
        #[arg(long, default_value_t = 12)]
        trim_tolerance: u8,

        /// Social blur-pad aspect reframing for video (9:16, 4:5, 1:1, 16:9)
        #[arg(long)]
        video_reframe: Option<String>,

        /// One-click image color filter preset (sepia, warm, cool, vintage, bw, invert)
        #[arg(long)]
        filter: Option<String>,

        /// Instant lossless video container remux (-c copy, zero re-encoding)
        #[arg(long)]
        remux: bool,

        /// FFT broadband voice noise reduction for audio/video
        #[arg(long)]
        denoise_audio: bool,

        /// Normalize audio loudness to EBU R128 (-16 LUFS)
        #[arg(long)]
        normalize_audio: bool,

        /// Automatically trim leading and trailing silence on audio exports
        #[arg(long)]
        trim_silence: bool,

        /// Deinterlace interlaced video footage (yadif)
        #[arg(long)]
        deinterlace: bool,

        /// Apply subtle unsharp mask to video
        #[arg(long)]
        video_sharpen: bool,

        /// Audio volume gain in dB (-20.0..=20.0)
        #[arg(long, default_value_t = 0.0)]
        gain_db: f32,

        /// Playback speed multiplier for audio/video (0.5..=4.0)
        #[arg(long, default_value_t = 1.0)]
        speed: f32,

        /// Automatic 1%-99% luminance histogram contrast stretch for images
        #[arg(long)]
        auto_levels: bool,

        /// Privacy blur redaction rectangle as normalized x,y,w,h (0.0..=1.0, repeatable)
        #[arg(long = "blur-region")]
        blur_regions: Vec<String>,

        /// Remove solid background color ("auto" samples corners, or "#RRGGBB")
        #[arg(long = "remove-bg")]
        remove_bg: Option<String>,

        /// Color distance tolerance (0..=120) for --remove-bg
        #[arg(long = "remove-bg-tolerance", default_value_t = 24)]
        remove_bg_tolerance: u8,

        /// Additional comma-separated image formats to export simultaneously (e.g. avif,jpg)
        #[arg(long)]
        also: Option<String>,

        /// Optional bottom caption bar text rendered below images
        #[arg(long)]
        caption: Option<String>,

        /// Duotone color grading pair as dark_hex,light_hex (e.g. #1e1b4b,#c084fc)
        #[arg(long)]
        duotone: Option<String>,

        /// Convert images to grayscale
        #[arg(long)]
        grayscale: bool,

        /// Apply unsharp mask to images
        #[arg(long)]
        sharpen: bool,

        /// Gaussian blur sigma for images (0.0..=20.0)
        #[arg(long, default_value_t = 0.0)]
        blur: f32,

        /// Pixelate / mosaic block size in px (0 = off, 2..=32)
        #[arg(long, default_value_t = 0)]
        pixelate: u32,

        /// Radial vignette strength (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        vignette: f32,

        /// Image brightness adjustment (-100..=100)
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)]
        brightness: i32,

        /// Image contrast adjustment (-100.0..=100.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        contrast: f32,

        /// Image saturation adjustment (-100.0..=100.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        saturation: f32,

        /// Rounded corner radius as % of min(width, height) (0..=50)
        #[arg(long, default_value_t = 0.0)]
        corner_radius: f32,

        /// Fill hex color for transparent pixels on JPG/BMP (default #ffffff)
        #[arg(long)]
        bg_hex: Option<String>,

        /// Rasterization DPI when converting PDFs to images (72..=300)
        #[arg(long, default_value_t = 150)]
        pdf_dpi: u16,

        /// 1-based page range when converting PDFs to images (e.g. "1-3,5")
        #[arg(long, default_value = "")]
        pdf_pages: String,

        /// Audio bitrate in kbps (32..=512, default 192)
        #[arg(long, default_value_t = 192)]
        audio_bitrate: u16,

        /// Optional audio sample rate in Hz (e.g. 44100, 48000)
        #[arg(long)]
        sample_rate: Option<u32>,

        /// Downmix audio to mono
        #[arg(long)]
        mono: bool,

        /// Optional .srt / .vtt subtitle file to burn into video (pure-Rust, no libass required)
        #[arg(long)]
        subtitle: Option<PathBuf>,

        /// Burned-in subtitle placement (social_safe, bottom, center, top)
        #[arg(long, default_value = "social_safe")]
        subtitle_pos: String,

        /// Burned-in subtitle creator style (viral_pill, bold_yellow, clean_outline, minimal)
        #[arg(long, default_value = "viral_pill")]
        subtitle_style: String,

        /// Burned-in subtitle font size as % of video height (2.0..=10.0, default 4.2)
        #[arg(long, default_value_t = 4.2)]
        subtitle_size: f32,

        /// Subtitle timing offset in seconds (negative = earlier, positive = later)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        subtitle_offset: f32,

        /// Also soft-mux subtitles as a toggleable track (mov_text / srt) for YouTube or VLC
        #[arg(long)]
        subtitle_soft: bool,

        /// Audio fade-in duration in seconds
        #[arg(long)]
        fade_in: Option<f32>,

        /// Audio fade-out duration in seconds
        #[arg(long)]
        fade_out: Option<f32>,

        /// Optional filename template (e.g. "{name}_{width}x{height}")
        #[arg(long, default_value = "")]
        naming_template: String,

        /// Optional PNG/SVG logo watermark image path (for images and videos)
        #[arg(long)]
        watermark: Option<PathBuf>,

        /// Optional text watermark overlay for images
        #[arg(long)]
        text_watermark: Option<String>,

        /// Watermark position (top_left, top_center, top_right, middle_left, center, middle_right, bottom_left, bottom_center, bottom_right, custom)
        #[arg(long, default_value = "bottom_right")]
        watermark_pos: String,

        /// Custom normalized X anchor (0.0..=1.0) when --watermark-pos custom
        #[arg(long)]
        watermark_x: Option<f32>,

        /// Custom normalized Y anchor (0.0..=1.0) when --watermark-pos custom
        #[arg(long)]
        watermark_y: Option<f32>,

        /// Watermark size as % of image width (3..80 for logo, 1.5..20 for text)
        #[arg(long)]
        watermark_size: Option<f32>,

        /// Watermark opacity (0.1..=1.0)
        #[arg(long, default_value_t = 0.8)]
        watermark_opacity: f32,

        /// Watermark edge margin in pixels
        #[arg(long, default_value_t = 24)]
        watermark_margin: u32,

        /// Text watermark hex color (default #ffffff)
        #[arg(long, default_value = "#ffffff")]
        watermark_color: String,

        /// Tile text watermark diagonally across the entire image
        #[arg(long)]
        tiled_watermark: bool,

        /// Mockup frame style (plain, browser_light, browser_dark, polaroid, film_strip)
        #[arg(long)]
        frame_style: Option<String>,

        /// Filter blend strength (0.0..=1.0, default 1.0)
        #[arg(long, default_value_t = 1.0)]
        filter_strength: f32,

        /// Optional custom .cube 3D LUT file path for image and video color grading
        #[arg(long)]
        lut: Option<PathBuf>,

        /// Optional FFmpeg-native video color look (cinematic, vintage, vivid, warm, cool, bw_tonal, super8)
        #[arg(long)]
        video_filter: Option<String>,

        /// White balance color temperature for images (-100.0 cool .. +100.0 warm)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        temperature: f32,

        /// White balance tint for images (-100.0 green .. +100.0 magenta)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        tint: f32,

        /// Single-pass handheld video stabilization (FFmpeg deshake)
        #[arg(long)]
        stabilize: bool,

        /// Center-crop video edge-to-edge instead of blur-padding when --video-reframe is set
        #[arg(long)]
        reframe_crop: bool,

        /// Exposure compensation in EV stops for images (-2.0..=2.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        exposure: f32,

        /// Shadow tone recovery for images (-100.0..=100.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        shadows: f32,

        /// Highlight tone recovery for images (-100.0..=100.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        highlights: f32,

        /// Sync smooth black video fade-in / fade-out with --fade-in / --fade-out
        #[arg(long)]
        video_fade: bool,

        /// Automatically detect and crop black letterbox/pillarbox bars on video
        #[arg(long)]
        auto_crop_black: bool,

        /// Midtone local contrast / clarity for images (-100.0..=100.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        clarity: f32,

        /// Analog monochrome film grain strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        grain: f32,

        /// Speed-independent audio pitch shift in semitones (-12.0..=12.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        pitch: f32,

        /// Apply subtle cinematic dark vignette to video
        #[arg(long)]
        video_vignette: bool,

        /// Hue rotation in degrees for images (-180.0..=180.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        hue: f32,

        /// Split-toning as shadow_hex,highlight_hex[,strength] (e.g. #0ea5e9,#f59e0b,0.5)
        #[arg(long)]
        split_tone: Option<String>,

        /// Studio audio EQ preset (podcast, bass_boost, treble_boost, telephone)
        #[arg(long)]
        audio_eq: Option<String>,

        /// Optional start time in seconds when video watermark(s) appear
        #[arg(long)]
        watermark_start: Option<f64>,

        /// Optional end time in seconds when video watermark(s) disappear
        #[arg(long)]
        watermark_end: Option<f64>,

        /// 35mm analog film halation / warm highlight bloom for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        halation: f32,

        /// Horizontal RGB chromatic aberration lens fringe offset in pixels (0..=12)
        #[arg(long, default_value_t = 0)]
        chromatic_aberration: u32,

        /// Video brightness adjustment (-1.0..=1.0, default 0.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        video_brightness: f32,

        /// Video contrast multiplier (0.2..=2.0, default 1.0)
        #[arg(long, default_value_t = 1.0)]
        video_contrast: f32,

        /// Video saturation multiplier (0.0..=3.0, default 1.0)
        #[arg(long, default_value_t = 1.0)]
        video_saturation: f32,

        /// Atmospheric dehaze / haze removal for images (0..=100)
        #[arg(long, default_value_t = 0.0)]
        dehaze: f32,

        /// Solid gallery mat border thickness in pixels around images (0..=400)
        #[arg(long, default_value_t = 0)]
        border_px: u32,

        /// Solid gallery mat border hex color (e.g. #ffffff or #111111)
        #[arg(long)]
        border_hex: Option<String>,

        /// Broadcast voice/audio dynamic range compressor (FFmpeg acompressor)
        #[arg(long)]
        compress_audio: bool,

        /// Render video in monochrome grayscale (hue=s=0)
        #[arg(long)]
        video_grayscale: bool,

        /// Gaussian blur sigma for B-roll/privacy video backgrounds (0.0..=20.0)
        #[arg(long, default_value_t = 0.0)]
        video_blur: f32,

        /// Fine horizon-leveling rotation angle in degrees (-45.0..=45.0) with auto inscribed crop
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        straighten: f32,

        /// Tilt-shift miniature depth blur strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        tilt_shift: f32,

        /// Seamless video loop multiplier (1..=10, default 1)
        #[arg(long, default_value_t = 1)]
        loop_count: u32,

        /// Analog cinema film grain strength for video (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        video_grain: f32,

        /// 80 Hz broadcast high-pass rumble/wind filter for audio (highpass=f=80)
        #[arg(long)]
        audio_highpass: bool,

        /// Selective color splash target hue in degrees (0..=360); desaturates all other hues
        #[arg(long)]
        color_splash: Option<f32>,

        /// Hue tolerance window in degrees (5..=90, default 28) for --color-splash
        #[arg(long, default_value_t = 28.0)]
        color_splash_tolerance: f32,

        /// Posterize bit-depth quantization levels for images (0 = off, 2..=16)
        #[arg(long, default_value_t = 0)]
        posterize: u8,

        /// Spatial-temporal low-light video denoiser (hqdn3d)
        #[arg(long)]
        video_denoise: bool,

        /// 2.39:1 anamorphic widescreen cinema letterbox bars for video
        #[arg(long)]
        cinema_bars: bool,

        /// Stereo field widener for audio (extrastereo)
        #[arg(long)]
        stereo_widen: bool,

        /// Orton dreamy photographic glow strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        orton_glow: f32,

        /// Charcoal ink edge-detection sketch blend strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        sketch: f32,

        /// Video midtone gamma curve adjustment (0.2..=3.0, default 1.0)
        #[arg(long, default_value_t = 1.0)]
        video_gamma: f32,

        /// LED/timelapse luminance deflicker filter for video
        #[arg(long)]
        deflicker: bool,

        /// Broadcast brickwall peak limiter for audio (alimiter)
        #[arg(long)]
        audio_limiter: bool,

        /// Flexible custom crop box (normalized x,y,width,height in 0..1, e.g. 0.1,0.1,0.8,0.8)
        #[arg(long)]
        crop_box: Option<String>,

        /// Flexible custom crop box specifically for video (normalized x,y,width,height in 0..1)
        #[arg(long)]
        video_crop: Option<String>,

        /// Print/comic circular halftone dot-screen cell size for images (0 = off, 4..=24)
        #[arg(long, default_value_t = 0)]
        halftone: u32,

        /// Radial center-outward action zoom blur strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        radial_blur: f32,

        /// Video color temperature warm/cool shift (-1.0..=1.0, default 0.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        video_temp: f32,

        /// Video privacy mosaic pixelation block size (0 = off, 4..=48)
        #[arg(long, default_value_t = 0)]
        video_pixelate: u32,

        /// Studio room ambience reverb for audio (aecho)
        #[arg(long)]
        audio_reverb: bool,

        /// Analog darkroom Sabattier solarize threshold for images (0 = off, 32..=224)
        #[arg(long, default_value_t = 0)]
        solarize: u8,

        /// Directional 3D relief emboss blend strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        emboss: f32,

        /// Artistic painterly oil-paint brush radius for images (0 = off, 1..=6)
        #[arg(long, default_value_t = 0)]
        oil_paint: u32,

        /// False-color thermal heatmap blend strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        thermal: f32,

        /// Mix external --replace-audio track as background music at this volume (0.05..=1.0) instead of replacing original audio
        #[arg(long)]
        mix_audio_vol: Option<f32>,

        /// Floyd-Steinberg retro error-diffusion dithering levels per channel for images (0 = off, 2..=16)
        #[arg(long, default_value_t = 0)]
        dither: u8,

        /// Prussian-blue cyanotype blueprint toning strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        cyanotype: f32,

        /// Video hue rotation in degrees (-180.0..=180.0)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        video_hue: f32,

        /// Apply dreamy frame-blended motion blur to video (FFmpeg tblend)
        #[arg(long)]
        video_motion_blur: bool,

        /// Apply stereo audio chorus / lo-fi shimmer (FFmpeg chorus)
        #[arg(long)]
        audio_chorus: bool,

        /// Horizontal red/cyan 3D anaglyph stereoscopic pixel shift for images (0 = off, 2..=24)
        #[arg(long, default_value_t = 0)]
        anaglyph: u32,

        /// Electric cyan/magenta Sobel neon edge glow strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        neon_edges: f32,

        /// Chromatic RGB split glitch pixel shift for video (0 = off, 1..=16)
        #[arg(long, default_value_t = 0)]
        video_rgb_shift: u32,

        /// Crisp high-contrast black-and-white film noir look for video
        #[arg(long)]
        video_noir: bool,

        /// Classic underwater / muffled low-pass audio filter (lowpass=f=600)
        #[arg(long)]
        audio_muffle: bool,

        /// Enable word-by-word karaoke active-word highlight for burned-in subtitles
        #[arg(long)]
        subtitle_karaoke: bool,

        /// Accent hex color for karaoke active-word highlight (default #facc15)
        #[arg(long, default_value = "#facc15")]
        subtitle_accent: String,

        /// Optional hex color for an animated top-edge viral video progress bar (e.g. #6366f1)
        #[arg(long)]
        progress_bar: Option<String>,

        /// Apply 4-way symmetrical kaleidoscope mirror to images
        #[arg(long)]
        kaleidoscope: bool,

        /// 1-bit high-contrast graphic stencil cutout threshold for images (0 = off, 32..=224)
        #[arg(long, default_value_t = 0)]
        stencil: u8,

        /// Retro CRT horizontal scanlines strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        scanlines: f32,

        /// RGB channel swap or false-color Infrared Aerochrome look (rbg, grb, bgr, infrared)
        #[arg(long)]
        channel_swap: Option<String>,

        /// Gray-World automatic white balance color-cast removal for images
        #[arg(long)]
        auto_wb: bool,

        /// 35mm analog warm film-edge light leak strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        light_leak: f32,

        /// Optional branded corner QR code URL/text overlay stamped onto images or videos
        #[arg(long)]
        qr_overlay: Option<String>,

        /// Corner QR overlay position (top_left, top_right, bottom_left, bottom_right, center)
        #[arg(long, default_value = "bottom_right")]
        qr_overlay_pos: String,

        /// Corner QR overlay size as % of image/video width (6..=45, default 16)
        #[arg(long, default_value_t = 16.0)]
        qr_overlay_size: f32,

        /// Optional Scan-Me CTA label beneath the corner QR overlay
        #[arg(long)]
        qr_overlay_label: Option<String>,

        /// Radial barrel/pincushion lens distortion for images (-1.0 de-fish to +1.0 fisheye)
        #[arg(long, allow_hyphen_values = true, default_value_t = 0.0)]
        lens_distortion: f32,

        /// Glossy floor mirror reflection height as % of image height (0 = off, 5..=50)
        #[arg(long, default_value_t = 0)]
        reflection: u8,

        /// Optional hex color for a live reactive bottom audio waveform overlay on video (e.g. "#6366f1")
        #[arg(long)]
        audio_wave: Option<String>,

        /// Fill aspect-ratio padding bars with a zoom-blurred darkened copy of the image
        #[arg(long)]
        pad_blur: bool,

        /// Broadcast lower-third title card text burned onto video
        #[arg(long)]
        lower_third: Option<String>,

        /// Optional subtitle line beneath the lower-third title card
        #[arg(long)]
        lower_third_sub: Option<String>,

        /// Accent hex color for the lower-third vertical bar (default "#6366f1")
        #[arg(long, default_value = "#6366f1")]
        lower_third_accent: String,

        /// Lower-third start time in seconds (default 0.5)
        #[arg(long, default_value_t = 0.5)]
        lower_third_start: f32,

        /// Lower-third display duration in seconds (default 5.0)
        #[arg(long, default_value_t = 5.0)]
        lower_third_dur: f32,

        /// Cinematic highlight bloom glow strength for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        bloom: f32,

        /// Horizontal 3D perspective tilt for images (-1.0 left to +1.0 right)
        #[arg(long, allow_hyphen_values = true, default_value_t = 0.0)]
        perspective_tilt: f32,

        /// Cinema Black Pro-Mist highlight diffusion & shadow lift for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        mist: f32,

        /// Adaptive local contrast / micro-detail enhance for images (0.0..=1.0)
        #[arg(long, default_value_t = 0.0)]
        detail_enhance: f32,

        /// Broadcast voice noise gate for audio (agate)
        #[arg(long)]
        audio_gate: bool,

        /// Instant color negative inversion for video (negate)
        #[arg(long)]
        video_negate: bool,

        /// Sobel edge-detect outline for video (edgedetect)
        #[arg(long)]
        video_edges: bool,

        /// Replace keyed/solid background with another photo (Green Screen / BG Replace)
        #[arg(long)]
        replace_bg: Option<PathBuf>,
    },

    /// Display detected CPU cores, FFmpeg status, and GPU hardware encoders
    Info,

    /// Inspect EXIF, GPS, video/audio codec, or PDF metadata for a file
    Inspect {
        /// File to inspect
        file: PathBuf,
    },

    /// Merge multiple images into a single multi-page PDF
    PdfMerge {
        /// Ordered input image files
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output PDF file path
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Page fit: fit, a4, letter
        #[arg(long, default_value = "fit")]
        fit: String,
    },

    /// Generate a complete Web & PWA Favicon / App Icon Pack from a logo
    IconPack {
        /// Source logo image (PNG/SVG/WebP)
        input: PathBuf,
        /// Output directory
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
    },

    /// Stitch multiple images into a Contact Sheet / Grid collage
    Grid {
        /// Ordered input image files
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output image file path (e.g. sheet.png or sheet.webp)
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Number of columns (0 = auto)
        #[arg(long, default_value_t = 0)]
        cols: u32,
        /// Cell width/height in pixels
        #[arg(long, default_value_t = 400)]
        cell_size: u32,
        /// Gap between cells in pixels
        #[arg(long, default_value_t = 16)]
        gap: u32,
        /// Render filename captions beneath every tile
        #[arg(long)]
        labels: bool,
    },

    /// Concatenate multiple videos into a single MP4
    VideoMerge {
        /// Ordered input video files
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output MP4 file path
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Merge multiple PDF files losslessly into a single PDF
    PdfConcat {
        /// Ordered input PDF files
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Output PDF file path
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Find exact and visually near-duplicate images using perceptual dHash
    Dedupe {
        /// Input image files or folders
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Max Hamming distance (0 = exact perceptual match, default 5)
        #[arg(long, default_value_t = 5)]
        threshold: u32,
    },

    /// Compress / optimize a PDF file
    PdfCompress {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 120)]
        dpi: u16,
        #[arg(short = 'q', long, default_value_t = 70)]
        quality: u8,
    },

    /// Extract dominant brand color palette from an image
    Palette {
        input: PathBuf,
        #[arg(short = 'n', long, default_value_t = 6)]
        count: usize,
    },

    /// Generate a styled Pro QR code as SVG, PNG, WebP, JPG, or PDF
    Qr {
        /// Text or URL to encode
        content: String,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value = "#111827")]
        dark: String,
        #[arg(long, default_value = "#ffffff")]
        light: String,
        /// Optional diagonal gradient end hex color (e.g. #ec4899)
        #[arg(long)]
        gradient: Option<String>,
        /// Optional corner finder eye accent hex color
        #[arg(long)]
        eye_color: Option<String>,
        /// Transparent background (SVG / PNG / WebP)
        #[arg(long)]
        transparent: bool,
        /// Module shape (square, rounded, dots, diamond)
        #[arg(long, default_value = "square")]
        style: String,
        /// Corner finder eye shape (square, rounded, circle)
        #[arg(long, default_value = "square")]
        eye: String,
        /// Error correction level (l, m, q, h; auto-upgrades to h when --logo is set)
        #[arg(long, default_value = "m")]
        ec: String,
        /// Quiet zone margin in modules (1..=8, default 3)
        #[arg(long, default_value_t = 3)]
        margin: u8,
        /// Optional center brand logo image path (PNG, JPG, WebP, or SVG)
        #[arg(long)]
        logo: Option<PathBuf>,
        /// Center logo size as % of QR width (10..=28, default 20)
        #[arg(long, default_value_t = 20.0)]
        logo_scale: f32,
        /// Optional Scan-Me CTA frame label beneath the QR code (e.g. "SCAN ME")
        #[arg(long)]
        frame: Option<String>,
        #[arg(long, default_value_t = 1024)]
        size: u32,
    },

    /// Scan and decode all QR codes from an image file offline in pure Rust
    QrScan { input: PathBuf },

    /// Generate a batch of styled QR codes in parallel from a CSV or line-delimited text file
    QrBatch {
        /// Text/CSV file with `label,content` or one `content` per line
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(long, default_value = "png")]
        format: String,
        #[arg(long, default_value_t = 1024)]
        size: u32,
        #[arg(long, default_value = "#111827")]
        dark: String,
        #[arg(long, default_value = "#ffffff")]
        light: String,
        #[arg(long)]
        gradient: Option<String>,
        #[arg(long, default_value = "rounded")]
        style: String,
        #[arg(long, default_value = "rounded")]
        eye: String,
        #[arg(long)]
        logo: Option<PathBuf>,
        #[arg(long)]
        frame: Option<String>,
    },

    /// Concatenate multiple audio tracks into a single audio file
    AudioMerge {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Create a thumbnail storyboard grid from a video file
    Storyboard {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 9)]
        frames: u32,
        #[arg(long, default_value_t = 3)]
        cols: u32,
    },

    /// Convert an image and print its Base64 Data URL to stdout
    DataUrl {
        input: PathBuf,
        #[arg(short = 't', long, default_value = "webp")]
        to: String,
        #[arg(short = 'q', long, default_value_t = 82)]
        quality: u8,
    },

    /// Generate a Responsive Web srcset image bundle (320w..1920w) + HTML snippet
    Srcset {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(short = 't', long, default_value = "webp")]
        to: String,
        #[arg(short = 'q', long, default_value_t = 82)]
        quality: u8,
    },

    /// Losslessly rotate pages of a PDF clockwise (90, 180, or 270 degrees)
    PdfRotate {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(short = 'd', long, default_value_t = 90)]
        degrees: u16,
        /// Optional 1-based page range (e.g. "1,3-5"; omitted = all pages)
        #[arg(long)]
        pages: Option<String>,
    },

    /// Losslessly reorder or extract pages of a PDF (e.g. --pages "3,1-2")
    PdfReorder {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Ordered 1-based page specification (e.g. "3,1-2,5")
        #[arg(long)]
        pages: String,
    },

    /// Create a Before/After side-by-side or stacked comparison collage from two images
    Compare {
        first: PathBuf,
        second: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Stack top-to-bottom instead of side-by-side
        #[arg(long)]
        vertical: bool,
        #[arg(long, default_value = "Before")]
        left_label: String,
        #[arg(long, default_value = "After")]
        right_label: String,
    },

    /// Extract a frame sequence from a video at a given FPS
    Frames {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(long, default_value_t = 1.0)]
        fps: f32,
        #[arg(short = 't', long, default_value = "png")]
        to: String,
    },

    /// Render an audio track's waveform as a high-resolution PNG graphic
    Waveform {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1200)]
        width: u32,
        #[arg(long, default_value_t = 320)]
        height: u32,
        #[arg(long, default_value = "#6366f1")]
        color: String,
        #[arg(long, default_value = "#18181b")]
        bg: String,
    },

    /// Turn multiple images into an MP4 slideshow video
    Slideshow {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 3.0)]
        seconds: f32,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long)]
        audio: Option<PathBuf>,
    },

    /// Losslessly stamp diagonal watermark text onto every page of a PDF
    PdfStamp {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long)]
        text: String,
    },

    /// Slice an image into an equal cols x rows grid of tiles (e.g. 3x1 carousel)
    Slice {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(long, default_value_t = 3)]
        cols: u32,
        #[arg(long, default_value_t = 1)]
        rows: u32,
        #[arg(short = 't', long, default_value = "png")]
        to: String,
    },

    /// Losslessly add centered page numbers to every page of a PDF
    PdfNumber {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value = "{n} / {total}")]
        format: String,
    },

    /// Pack multiple images into a transparent sprite sheet + matching CSS coordinate map
    Sprite {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 4)]
        padding: u32,
    },

    /// Extract embedded raster images directly out of a PDF file (pure Rust)
    PdfImages {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
    },

    /// Combine a cover image and an audio track into a shareable MP4 video
    Audiogram {
        input: PathBuf,
        #[arg(long)]
        cover: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
    },

    /// Losslessly split a video or audio file into equal-duration chunks
    SplitMedia {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(long, default_value_t = 60.0)]
        seconds: f32,
    },

    /// Losslessly strip identifying metadata (/Info & XMP) from a PDF file
    PdfClean {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Extract plain text page-by-page from a PDF offline (prints to stdout or saves to -o)
    PdfText {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
    },

    /// Generate a 5-platform Social Media Kit (OG, YouTube, IG Square, IG Story, X Header)
    SocialKit {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(short = 't', long, default_value = "jpg")]
        to: String,
    },

    /// Extract a single crisp poster/cover frame from a video at a timestamp
    Poster {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1.0)]
        at: f32,
    },

    /// Convert a light-background PDF into an eye-friendly dark-mode PDF
    PdfDark {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Create a looping animated GIF from 2+ images in pure Rust (zero FFmpeg)
    MakeGif {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 300)]
        delay_ms: u32,
        #[arg(long)]
        max_width: Option<u32>,
    },

    /// Extract every frame of an animated GIF into numbered images in pure Rust
    GifFrames {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        #[arg(short = 't', long, default_value = "png")]
        to: String,
    },

    /// Export a PDF as clean RAG-ready Markdown (.md) with YAML frontmatter
    PdfMd {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
    },

    /// Impose pairs of PDF pages side-by-side (2-Up) onto landscape sheets
    Pdf2up {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Stitch 2+ images vertically or horizontally at full resolution
    Stitch {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value = "vertical")]
        direction: String,
        #[arg(long, default_value_t = 0)]
        gap: u32,
        #[arg(long, default_value = "#ffffff")]
        bg: String,
    },

    /// Losslessly set PDF document metadata (/Title, /Author, /Subject, /Keywords)
    PdfMeta {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        keywords: Option<String>,
    },

    /// Generate a tiny (< 1 KB) blurred inline Base64 WebP LQIP placeholder
    Lqip {
        input: PathBuf,
        #[arg(long, default_value_t = 24)]
        width: u32,
    },

    /// Losslessly detect and remove blank (near-white) pages from a PDF
    PdfDeblank {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0.995)]
        threshold: f32,
    },

    /// Compute a visual pixel diff highlight PNG between two images
    Diff {
        first: PathBuf,
        second: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Per-channel delta tolerance (0-255, default 10)
        #[arg(long, default_value_t = 10)]
        threshold: u8,
    },

    /// Search text across one or more PDF files offline
    PdfGrep {
        /// Substring query to search for
        query: String,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Match exact letter case
        #[arg(long)]
        case_sensitive: bool,
    },

    /// Losslessly interleave two PDFs (odd and even pages from a duplex scan)
    PdfInterleave {
        odd: PathBuf,
        even: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Reverse the even PDF page order (standard single-sided ADF duplex scan)
        #[arg(long)]
        reverse_even: bool,
    },

    /// Losslessly auto-crop excess white margins on every page of a PDF
    PdfCrop {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Padding to preserve around detected content in PDF points (default 18.0 = 0.25 in)
        #[arg(long, default_value_t = 18.0)]
        margin_pt: f32,
    },

    /// Impose a PDF into printer-ready saddle-stitch 2-up booklet spreads
    PdfBooklet {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Rasterization DPI (72..=240, default 150)
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Normalize mixed-size PDF pages onto uniform A4 or US Letter sheets
    PdfNormalize {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Target page size: a4 or letter (default a4)
        #[arg(long, default_value = "a4")]
        size: String,
        /// Rasterization DPI (72..=240, default 150)
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Tile each page of a PDF into a printable cols x rows wall poster grid
    PdfPoster {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Number of horizontal columns (1..=6, default 2)
        #[arg(long, default_value_t = 2)]
        cols: u32,
        /// Number of vertical rows (1..=6, default 2)
        #[arg(long, default_value_t = 2)]
        rows: u32,
        /// Rasterization DPI (72..=240, default 150)
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Losslessly stamp vector header and/or footer text on every page of a PDF ({n}/{total})
    PdfHeaderFooter {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Optional top header text (supports {n} and {total})
        #[arg(long)]
        header: Option<String>,
        /// Optional bottom footer text (supports {n} and {total})
        #[arg(long)]
        footer: Option<String>,
    },

    /// Convert a color PDF into a crisp, smaller true 8-bit DeviceGray print-saver PDF
    PdfGrayscale {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Rasterization DPI (72..=240, default 150)
        #[arg(long, default_value_t = 150)]
        dpi: u16,
        /// JPEG quality (30..=95, default 80)
        #[arg(short = 'q', long, default_value_t = 80)]
        quality: u8,
    },

    /// Losslessly stamp sequential legal/archival Bates numbers on every page of a PDF
    PdfBates {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Prefix string (e.g. "DOC-" or "EXHIBIT-")
        #[arg(long, default_value = "DOC-")]
        prefix: String,
        /// Starting sequence number (default 1)
        #[arg(long, default_value_t = 1)]
        start: u64,
        /// Zero-padding digit width (1..=12, default 6)
        #[arg(long, default_value_t = 6)]
        digits: usize,
    },

    /// Losslessly stamp a PNG, SVG, WebP, or JPG logo/signature image onto every page of a PDF
    PdfStampLogo {
        input: PathBuf,
        /// Path to logo or signature image (PNG, SVG, WebP, JPG)
        #[arg(long)]
        logo: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Logo width as percentage of page width (2..=95, default 18)
        #[arg(long, default_value_t = 18.0)]
        scale: f32,
        /// Position: top-left, top-right, center, bottom-left, bottom-right
        #[arg(long, default_value = "bottom-right")]
        pos: String,
    },

    /// Losslessly expand PDF page margins in points (for binding gutters or note space)
    PdfMargins {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Left margin in PDF points (72 pt = 1 inch, default 36)
        #[arg(long, default_value_t = 36.0)]
        left: f32,
        /// Right margin in PDF points (default 0)
        #[arg(long, default_value_t = 0.0)]
        right: f32,
        /// Top margin in PDF points (default 0)
        #[arg(long, default_value_t = 0.0)]
        top: f32,
        /// Bottom margin in PDF points (default 0)
        #[arg(long, default_value_t = 0.0)]
        bottom: f32,
    },

    /// Losslessly stamp a scannable QR code onto every page of a PDF
    PdfStampQr {
        input: PathBuf,
        /// URL or text content encoded into the QR code
        #[arg(long)]
        text: String,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// QR code width/height in PDF points (36..=220, default 72 = 1 inch)
        #[arg(long, default_value_t = 72.0)]
        size_pt: f32,
        /// Position: top-left, top-right, center, bottom-left, bottom-right
        #[arg(long, default_value = "bottom-right")]
        pos: String,
    },

    /// Losslessly strip all comments, sticky notes, highlights, and link annotations from a PDF
    PdfStripAnnots {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Losslessly crop every page of a PDF to a normalized region (x,y,width,height in 0..1)
    PdfCropBox {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Normalized top-left crop box 'x,y,width,height' (0.0..=1.0, e.g. 0.1,0.1,0.8,0.8)
        #[arg(long = "box")]
        crop_box: String,
    },

    /// Losslessly split a multi-page PDF into separate Odd and Even page PDFs
    PdfSplitOddEven {
        input: PathBuf,
        /// Output path for odd pages (1, 3, 5...)
        #[arg(long)]
        odd: PathBuf,
        /// Output path for even pages (2, 4, 6...)
        #[arg(long)]
        even: PathBuf,
    },

    /// Losslessly duplicate every page of a PDF N times (collated or uncollated)
    PdfDuplicate {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Number of copies (2..=10, default 2)
        #[arg(long, default_value_t = 2)]
        copies: usize,
        /// Group identical pages together (1,1, 2,2) instead of collating (1,2, 1,2)
        #[arg(long)]
        uncollated: bool,
    },

    /// Losslessly split a PDF into fixed-size multi-page chunks (e.g. every N pages)
    PdfSplitChunks {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output_dir: PathBuf,
        /// Number of pages per output chunk PDF (default 5)
        #[arg(long, default_value_t = 5)]
        pages_per_chunk: usize,
    },

    /// Impose 4 PDF pages per landscape A4 sheet (2x2 handout grid)
    Pdf4up {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Convert and time-shift .srt / .vtt subtitle files in pure Rust
    SrtConvert {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Timing shift in seconds (negative = earlier, positive = later)
        #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
        offset: f64,
    },

    /// Generate evenly timed .srt / .vtt subtitles from a plain-text voiceover script
    SrtFromText {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Total target clip duration in seconds
        #[arg(long, default_value_t = 15.0)]
        duration: f64,
        /// Max characters per mobile subtitle line (default 32)
        #[arg(long, default_value_t = 32)]
        max_chars: usize,
    },

    /// Losslessly insert blank note pages after every N pages of a PDF
    PdfInsertBlanks {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Insert a blank page after every N pages (default 1 = after every page)
        #[arg(long, default_value_t = 1)]
        after_every: usize,
    },

    /// Prepend a clean vector A4 title/cover page losslessly to a PDF
    PdfCover {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Cover page main title
        #[arg(long)]
        title: String,
        /// Optional cover page subtitle
        #[arg(long)]
        subtitle: Option<String>,
        /// Optional cover page author / date footer
        #[arg(long)]
        author: Option<String>,
    },

    /// Export all pages of a PDF as a single continuous vertical scrolling image
    PdfLongImage {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 150)]
        dpi: u16,
        #[arg(long, default_value_t = 16)]
        gap: u32,
    },

    /// Generate a printable multi-page A4 PDF sticker/label sheet of QR codes from a CSV/text file
    QrSheet {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 3)]
        cols: usize,
        #[arg(long, default_value_t = 4)]
        rows: usize,
        #[arg(long, default_value = "#111827")]
        dark: String,
        #[arg(long, default_value = "#ffffff")]
        light: String,
        #[arg(long)]
        gradient: Option<String>,
        #[arg(long, default_value = "rounded")]
        style: String,
        #[arg(long, default_value = "rounded")]
        eye: String,
        #[arg(long)]
        logo: Option<PathBuf>,
        #[arg(long)]
        frame: Option<String>,
    },

    /// Composite two videos side-by-side (or top/bottom) for Before/After comparison
    VideoCompare {
        first: PathBuf,
        second: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Stack top-and-bottom instead of side-by-side
        #[arg(long)]
        vertical: bool,
    },

    /// Composite a secondary Picture-in-Picture (PiP) overlay video inside any corner of a primary video
    VideoPip {
        main: PathBuf,
        overlay: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Corner anchor (top_left, top_right, bottom_left, bottom_right, center)
        #[arg(long, default_value = "bottom_right")]
        pos: String,
        /// Overlay width as % of main video width (10..=50, default 28)
        #[arg(long, default_value_t = 28.0)]
        scale: f32,
        /// Edge margin in pixels (default 24)
        #[arg(long, default_value_t = 24)]
        margin: u32,
    },

    /// Scan every page of a PDF offline in parallel and extract all embedded QR codes
    PdfQrScan {
        input: PathBuf,
        #[arg(long, default_value_t = 150)]
        dpi: u16,
    },

    /// Composite 2 to 4 videos into a synchronized 2x2 multi-cam grid MP4
    VideoGrid {
        #[arg(required = true, num_args = 2..=4)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Per-tile width in pixels (default 640)
        #[arg(long, default_value_t = 640)]
        tile_width: u32,
        /// Per-tile height in pixels (default 360)
        #[arg(long, default_value_t = 360)]
        tile_height: u32,
    },

    /// Visually compare two PDFs page-by-page offline and write a highlighted Diff PDF
    PdfDiff {
        first: PathBuf,
        second: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long, default_value_t = 150)]
        dpi: u16,
        #[arg(long, default_value_t = 12)]
        threshold: u8,
    },

    /// Merge 2+ videos with smooth visual (xfade) and audio (acrossfade) transitions
    VideoXfade {
        #[arg(required = true, num_args = 2..)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Transition style (fade, dissolve, wipeleft, wiperight, slideleft, circleopen, smoothleft)
        #[arg(long, default_value = "fade")]
        transition: String,
        /// Transition duration in seconds (default 0.75)
        #[arg(long, default_value_t = 0.75)]
        duration: f32,
        /// Output width in pixels (default 1280)
        #[arg(long, default_value_t = 1280)]
        width: u32,
        /// Output height in pixels (default 720)
        #[arg(long, default_value_t = 720)]
        height: u32,
    },

    /// Permanently redact rectangular region(s) in a PDF by rasterizing and burning solid black bars
    PdfRedact {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Normalized redaction box x,y,w,h (0.0..=1.0), repeatable
        #[arg(long = "box", required = true)]
        boxes: Vec<String>,
        /// Optional 1-based page range (e.g. "1-2,4"; empty = all pages)
        #[arg(long, default_value = "")]
        pages: String,
        #[arg(long, default_value_t = 180)]
        dpi: u16,
    },

    /// Read lossless audio metadata tags (ID3, Vorbis, MP4, Opus, WAV) for 1 or N files
    AudioTagsRead {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// Output full JSON payload
        #[arg(long)]
        json: bool,
    },

    /// Losslessly write/bulk-edit audio tags & album cover art (zero re-encoding)
    AudioTagsWrite {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        artist: Option<String>,
        #[arg(long)]
        album: Option<String>,
        #[arg(long)]
        album_artist: Option<String>,
        #[arg(long)]
        year: Option<u32>,
        #[arg(long)]
        genre: Option<String>,
        #[arg(long)]
        track: Option<u32>,
        #[arg(long)]
        track_total: Option<u32>,
        #[arg(long)]
        disc: Option<u32>,
        #[arg(long)]
        disc_total: Option<u32>,
        #[arg(long)]
        composer: Option<String>,
        #[arg(long)]
        comment: Option<String>,
        #[arg(long)]
        bpm: Option<u32>,
        #[arg(long)]
        lyrics: Option<String>,
        #[arg(long)]
        copyright: Option<String>,
        #[arg(long)]
        encoded_by: Option<String>,
        /// Repeatable custom metadata tag in "key=value" format
        #[arg(long = "custom-tag")]
        custom_tags: Vec<String>,
        /// Embed front cover artwork from an image file (JPG/PNG/WebP)
        #[arg(long)]
        cover: Option<PathBuf>,
        /// Remove embedded cover artwork from all target files
        #[arg(long)]
        clear_cover: bool,
        /// Auto-number tracks sequentially (1..N) in input order
        #[arg(long)]
        auto_number: bool,
        /// Bulk text case transform (title, upper, lower, trim, underscores)
        #[arg(long)]
        case: Option<String>,
        /// Strip all metadata tags and cover art from all target files
        #[arg(long)]
        strip: bool,
    },

    /// Parse audio metadata tags from filenames (Kid3 style, e.g. "{track} - {artist} - {title}")
    AudioTagsFromName {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long, default_value = "{track} - {artist} - {title}")]
        pattern: String,
        /// Preview parsed tags without modifying files
        #[arg(long)]
        dry_run: bool,
    },

    /// Rename audio files from embedded tags (Kid3 style, e.g. "{track:02} - {title}")
    AudioRenameFromTags {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long, default_value = "{track:02} - {title}")]
        pattern: String,
        /// Preview renames without renaming files on disk
        #[arg(long)]
        dry_run: bool,
    },

    /// Export audio metadata tags of 1 or N files to a CSV spreadsheet
    AudioTagsExport {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Bulk-import edited audio tags from a CSV spreadsheet losslessly
    AudioTagsImport { csv: PathBuf },

    /// Generate a fade-in/fade-out Intro or Outro Title Card MP4 with silent stereo AAC audio
    VideoTitleCard {
        title: String,
        #[arg(short = 'o', long)]
        output: PathBuf,
        #[arg(long)]
        subtitle: Option<String>,
        #[arg(long, default_value = "#0f172a")]
        bg: String,
        #[arg(long, default_value = "#6366f1")]
        accent: String,
        #[arg(long, default_value_t = 3.5)]
        duration: f32,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
    },

    /// Extract all clickable hyperlinks and plain-text URLs from a PDF offline
    PdfLinks {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },

    /// Losslessly read XMP, EXIF, and IPTC AI provenance metadata from 1 or N images
    ImageMetaRead {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        /// Output full JSON payload
        #[arg(long)]
        json: bool,
    },

    /// Losslessly write/bulk-edit image metadata & IPTC AI provenance tags (zero re-encoding)
    ImageMetaWrite {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        creator: Option<String>,
        #[arg(long)]
        copyright: Option<String>,
        #[arg(long)]
        credit: Option<String>,
        /// Comma-separated keywords/tags (e.g. "sunset,travel,editorial")
        #[arg(long)]
        keywords: Option<String>,
        /// Star rating 0..=5
        #[arg(long)]
        rating: Option<u8>,
        #[arg(long)]
        software: Option<String>,
        #[arg(long)]
        date_created: Option<String>,
        #[arg(long)]
        city: Option<String>,
        #[arg(long)]
        country: Option<String>,
        #[arg(long)]
        web_statement: Option<String>,
        /// IPTC DigitalSourceType (unspecified, digital_capture, trained_algorithmic_media, composite_with_trained_algorithmic_media, algorithmic_media, digital_art)
        #[arg(long)]
        digital_source: Option<String>,
        /// AI generator tool (e.g. "Midjourney", "Flux", "Imagen", "DALL-E")
        #[arg(long)]
        ai_generator: Option<String>,
        /// AI model checkpoint/version (e.g. "v6.1", "Flux.1-Dev")
        #[arg(long)]
        ai_model: Option<String>,
        /// AI prompt text stored in XMP
        #[arg(long)]
        ai_prompt: Option<String>,
        /// AI generation seed
        #[arg(long)]
        ai_seed: Option<String>,
        /// PLUS DataMining AI training opt-in/opt-out (true or false)
        #[arg(long)]
        allow_ai_training: Option<bool>,
        /// Losslessly strip camera EXIF/GPS while preserving XMP & AI tags
        #[arg(long)]
        strip_gps: bool,
        /// Losslessly strip ALL EXIF, GPS, and XMP metadata from all target images
        #[arg(long)]
        strip_all: bool,
        /// Repeatable custom XMP tag in "key=value" format
        #[arg(long = "custom-tag")]
        custom_tags: Vec<String>,
    },

    /// Export image metadata & AI provenance tags of 1 or N photos to a CSV spreadsheet
    ImageMetaExport {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Bulk-import edited image metadata & AI tags from a CSV spreadsheet losslessly
    ImageMetaImport { csv: PathBuf },

    /// Auto-detect Stable Diffusion / ComfyUI / Midjourney PNG tEXt AI prompts and write standardized IPTC XMP tags
    ImageAutoDetectAi {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
    },

    /// Batch-rename photos from embedded metadata (e.g. "{date}_{creator}_{title}")
    ImageRenameFromMeta {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long, default_value = "{date}_{title}_{seq:03}")]
        pattern: String,
        /// Preview renames without modifying files on disk
        #[arg(long)]
        dry_run: bool,
    },

    /// Read lossless video container metadata, AI provenance tags & chapter markers (MP4, MOV, MKV, WebM)
    VideoMetaRead {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },

    /// Losslessly write/bulk-edit video metadata, AI provenance & YouTube chapter markers (zero re-encoding)
    VideoMetaWrite {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        artist: Option<String>,
        #[arg(long)]
        album: Option<String>,
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        genre: Option<String>,
        #[arg(long)]
        comment: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        copyright: Option<String>,
        /// IPTC DigitalSourceType (unspecified, digital_capture, trained_algorithmic_media, composite_with_trained_algorithmic_media, algorithmic_media, digital_art)
        #[arg(long)]
        digital_source: Option<String>,
        #[arg(long)]
        ai_generator: Option<String>,
        #[arg(long)]
        ai_model: Option<String>,
        #[arg(long)]
        ai_prompt: Option<String>,
        /// Path to a plain-text file with YouTube-style chapter lines (e.g. "00:00 Intro")
        #[arg(long)]
        chapters_file: Option<PathBuf>,
        /// Losslessly strip ALL container metadata & chapters from all target videos
        #[arg(long)]
        strip_all: bool,
        /// Repeatable custom container tag in "key=value" format
        #[arg(long = "custom-tag")]
        custom_tags: Vec<String>,
    },

    /// Export video metadata of 1 or N files to a CSV spreadsheet
    VideoMetaExport {
        #[arg(required = true, num_args = 1..)]
        inputs: Vec<PathBuf>,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Bulk-import edited video metadata from a CSV spreadsheet losslessly
    VideoMetaImport { csv: PathBuf },

    /// Extract clickable Table of Contents / Outline bookmarks from a PDF offline
    PdfBookmarks {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },

    /// Losslessly write or replace PDF Outline bookmarks (repeatable --bookmark "page:Title")
    PdfSetBookmarks {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Bookmark entry in "page:Title" format (e.g. "1:Introduction"), repeatable
        #[arg(long = "bookmark", required = true)]
        bookmarks: Vec<String>,
    },

    /// Render a single exact FFmpeg preview PNG frame at a timestamp with live color/FX filters
    VideoFramePreview {
        input: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Timestamp in seconds (default 0.0)
        #[arg(long, default_value_t = 0.0)]
        at: f64,
        #[arg(long)]
        video_filter: Option<String>,
        #[arg(long, allow_hyphen_values = true, default_value_t = 0.0)]
        brightness: f32,
        #[arg(long, default_value_t = 1.0)]
        contrast: f32,
        #[arg(long, default_value_t = 1.0)]
        saturation: f32,
        #[arg(long)]
        noir: bool,
        #[arg(long)]
        cinema_bars: bool,
    },

    /// List all 46 native video transitions (including the Top 10 World-Class shelf)
    VideoTransitions {
        #[arg(long)]
        json: bool,
    },

    /// Render a multi-track Wandel timeline project JSON (clips, transitions, crops, titles, audio)
    VideoEdit {
        /// Path to a TimelineProject .json file
        project: PathBuf,
        #[arg(short = 'o', long)]
        output: PathBuf,
    },

    /// Offline Text-to-Speech synthesis (Native OS voices or On-Demand Neural Piper voices)
    Tts {
        /// Text to speak (or pass --file)
        #[arg(long)]
        text: Option<String>,
        /// Optional script file (.txt, .md, .srt)
        #[arg(long)]
        file: Option<PathBuf>,
        /// Output audio path (.mp3, .wav, .m4a, .flac, .ogg)
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Speech engine: auto, system, piper, or kokoro
        #[arg(long, default_value = "auto")]
        engine: String,
        /// Voice ID (e.g. Samantha or en_US-amy-medium)
        #[arg(long)]
        voice: Option<String>,
        /// Speaking speed multiplier (0.5..2.0)
        #[arg(long, default_value_t = 1.0)]
        speed: f64,
        /// Pitch shift in semitones (-12..12)
        #[arg(long, default_value_t = 0.0)]
        pitch: f64,
        /// Apply EBU R128 loudness normalization (-16 LUFS)
        #[arg(long)]
        normalize: bool,
        /// Also generate calibrated .srt subtitle file alongside the audio
        #[arg(long)]
        srt: bool,
    },

    /// Auto transcript: turn speech in a video or audio file into subtitles or text, offline
    Transcribe {
        /// Source video or audio file
        input: PathBuf,
        /// Output path (.srt, .vtt or .txt)
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Whisper model: whisper-tiny, whisper-base or whisper-small (default: best installed)
        #[arg(long)]
        model: Option<String>,
        /// Spoken language code such as en or de (default: auto-detect)
        #[arg(long)]
        language: Option<String>,
        /// Translate the speech to English
        #[arg(long)]
        translate: bool,
        /// Start of the range to transcribe in seconds
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        /// End of the range to transcribe in seconds
        #[arg(long)]
        end: Option<f64>,
        /// Longest cue in characters
        #[arg(long, default_value_t = 84)]
        max_chars: usize,
        /// Prefix each .txt line with its timestamp
        #[arg(long)]
        timestamps: bool,
    },

    /// List available TTS voices (Native OS voices + Neural Piper voices)
    TtsVoices {
        #[arg(long)]
        json: bool,
    },

    /// Manage on-demand TTS, speech-to-text and Local LLM models (hosted on wandel.meghrazchi.com)
    AiModels {
        /// Action: list, download, or delete
        action: String,
        /// Model ID (required for download/delete)
        model_id: Option<String>,
        /// Optional category filter for list: tts, stt or llm
        #[arg(long)]
        category: Option<String>,
        /// Refresh remote catalog from model source base URL
        #[arg(long)]
        refresh: bool,
        /// Optional custom model mirror base URL (default: https://wandel.meghrazchi.com or WANDEL_MODELS_BASE_URL)
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        json: bool,
    },

    /// Convert a PDF document directly into an offline narrated audiobook (+ optional .srt)
    PdfAudiobook {
        /// Source PDF path
        input: PathBuf,
        /// Output audio path (.mp3, .m4a, .wav)
        #[arg(short = 'o', long)]
        output: PathBuf,
        /// Speech engine: auto, system, piper, or kokoro
        #[arg(long, default_value = "auto")]
        engine: String,
        /// Voice ID
        #[arg(long)]
        voice: Option<String>,
        /// Speaking speed multiplier (0.5..2.0)
        #[arg(long, default_value_t = 1.0)]
        speed: f64,
        /// Also generate .srt subtitles
        #[arg(long)]
        srt: bool,
    },

    /// Start the headless Wandel MCP (Model Context Protocol) server over stdio or local HTTP
    Mcp {
        /// Optional sandbox root directory (repeatable; restricts all MCP file access)
        #[arg(long = "allowed-dir")]
        allowed_dirs: Vec<PathBuf>,

        /// Optional local HTTP bind address (e.g. 127.0.0.1:3847). If omitted, runs over stdio.
        #[arg(long)]
        http: Option<String>,

        /// Optional Bearer token required for Authorization header when --http is enabled
        #[arg(long)]
        token: Option<String>,
    },

    /// Execute a multi-step composable JSON media pipeline recipe headlessly
    Pipeline {
        /// Path to JSON recipe file containing { "steps": [...] }
        recipe: PathBuf,
    },
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let exe_ext = if cfg!(windows) { ".exe" } else { "" };

    // 1. Sibling binary next to `wandel` (e.g. bundled sidecars or custom install dir)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let direct = dir.join(format!("{}{}", name, exe_ext));
            if direct.is_file() {
                return Some(direct);
            }
        }
    }

    // 2. macOS Wandel.app bundled FFmpeg/FFprobe sidecars (works under Claude Desktop minimal PATH)
    #[cfg(target_os = "macos")]
    {
        let app_bin = PathBuf::from("/Applications/Wandel.app/Contents/MacOS").join(name);
        if app_bin.is_file() {
            return Some(app_bin);
        }
    }

    // 3. Standard PATH lookup
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(format!("{}{}", name, exe_ext));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    // 4. Common Homebrew / system paths (Claude Desktop on macOS omits /opt/homebrew/bin from PATH)
    #[cfg(unix)]
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let candidate = PathBuf::from(dir).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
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

fn main() {
    // Windows defaults to a 1 MB main-thread stack, which is too small for the
    // debug-mode clap parser + 25-subcommand dispatch frame. Run on an 8 MB stack.
    let handle = std::thread::Builder::new()
        .name("wandel-main".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(run)
        .expect("Failed to spawn main worker thread");
    if let Err(err) = handle.join() {
        std::panic::resume_unwind(err);
    }
}

fn run() {
    let cli = Cli::parse();
    let ffmpeg = find_in_path("ffmpeg");
    let ffprobe = find_in_path("ffprobe");

    match cli.command {
        Commands::Info => {
            let hw = probe_hardware(ffmpeg.as_deref(), ffprobe.as_deref());
            println!("Wandel CLI v{}", env!("CARGO_PKG_VERSION"));
            println!("  CPU Cores:       {}", hw.cpu_cores);
            println!(
                "  FFmpeg:          {}",
                if hw.ffmpeg_available {
                    ffmpeg
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "available".into())
                } else {
                    "not found".into()
                }
            );
            println!(
                "  GPU Backend:     {}",
                hw.gpu_backend_name.as_deref().unwrap_or("CPU only")
            );
            println!(
                "  H.264 HW:        {}",
                hw.h264_hw_encoder.as_deref().unwrap_or("software")
            );
            println!(
                "  H.265 HW:        {}",
                hw.h265_hw_encoder.as_deref().unwrap_or("software")
            );
        }
        Commands::Inspect { file } => match inspect_detailed_metadata(&file, ffprobe.as_deref()) {
            Some(meta) => {
                println!("{} ({} bytes)", meta.file_name, meta.size_bytes);
                if meta.has_gps_warning {
                    println!("  [WARN] GPS / location metadata detected!");
                }
                for entry in meta.entries {
                    println!("  {:<18} {}", format!("{}:", entry.label), entry.value);
                }
            }
            None => {
                eprintln!("Unsupported or unreadable file: {}", file.display());
                std::process::exit(1);
            }
        },
        Commands::PdfMerge {
            inputs,
            output,
            fit,
        } => {
            let page_fit = match fit.to_ascii_lowercase().as_str() {
                "a4" => PdfPageFit::A4,
                "letter" => PdfPageFit::Letter,
                _ => PdfPageFit::FitToImage,
            };
            match merge_images_to_pdf(
                &inputs,
                &output,
                &ImageSettings::default(),
                page_fit,
                ffmpeg.as_deref(),
            ) {
                Ok(bytes) => println!(
                    "Merged {} image(s) -> {} ({:.1} KB)",
                    inputs.len(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF merge failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::IconPack { input, output_dir } => {
            match generate_icon_pack(&input, &output_dir, ffmpeg.as_deref()) {
                Ok(files) => println!(
                    "Generated {} icon pack files in {}",
                    files.len(),
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("Icon pack failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Grid {
            inputs,
            output,
            cols,
            cell_size,
            gap,
            labels,
        } => {
            let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("png");
            let fmt = ImageFormat::from_extension(ext).unwrap_or(ImageFormat::Png);
            let opts = ContactSheetOptions {
                columns: cols,
                cell_size,
                gap_px: gap,
                show_labels: labels,
                ..Default::default()
            };
            let img_settings = ImageSettings {
                format: fmt,
                ..Default::default()
            };
            match create_contact_sheet(&inputs, &output, &opts, &img_settings, ffmpeg.as_deref()) {
                Ok(bytes) => println!(
                    "Created contact sheet ({} tiles) -> {} ({:.1} KB)",
                    inputs.len(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Grid failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoMerge { inputs, output } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            let hw = probe_hardware(Some(ffmpeg_bin), ffprobe.as_deref());
            match merge_videos(&inputs, &output, &VideoSettings::default(), &hw, ffmpeg_bin) {
                Ok(bytes) => println!(
                    "Merged {} video(s) -> {} ({:.1} KB)",
                    inputs.len(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Video merge failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfConcat { inputs, output } => match merge_pdfs(&inputs, &output) {
            Ok(bytes) => println!(
                "Merged {} PDF(s) -> {} ({:.1} KB)",
                inputs.len(),
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF concat failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Dedupe { inputs, threshold } => {
            let inspected = inspect_paths(&inputs, ffmpeg.as_deref(), ffprobe.as_deref());
            let img_paths: Vec<PathBuf> = inspected
                .into_iter()
                .filter(|m| m.media_kind == wandel_core::MediaKind::Image)
                .map(|m| PathBuf::from(m.path))
                .collect();
            let groups = find_duplicate_images(&img_paths, threshold, ffmpeg.as_deref());
            if groups.is_empty() {
                println!("No duplicates found across {} image(s).", img_paths.len());
            } else {
                println!("Found {} duplicate group(s):", groups.len());
                for (i, g) in groups.iter().enumerate() {
                    println!("  Group {} | Keep: {}", i + 1, g.keeper);
                    for d in &g.duplicates {
                        println!("    Duplicate: {}", d);
                    }
                }
            }
        }
        Commands::PdfCompress {
            input,
            output,
            dpi,
            quality,
        } => match compress_pdf(&input, &output, dpi, quality) {
            Ok(bytes) => println!(
                "Compressed PDF -> {} ({:.1} KB)",
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF compress failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Palette { input, count } => {
            match extract_color_palette(&input, count, ffmpeg.as_deref()) {
                Ok(swatches) => {
                    for s in swatches {
                        println!(
                            "  {}  rgb({:3}, {:3}, {:3})  ({:.1}%)",
                            s.hex, s.r, s.g, s.b, s.percent
                        );
                    }
                }
                Err(e) => {
                    eprintln!("Palette extraction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Qr {
            content,
            output,
            dark,
            light,
            gradient,
            eye_color,
            transparent,
            style,
            eye,
            ec,
            margin,
            logo,
            logo_scale,
            frame,
            size,
        } => {
            let opts = wandel_core::QrOptions {
                dark_hex: dark,
                light_hex: light,
                gradient_hex: gradient,
                eye_hex: eye_color,
                transparent_bg: transparent,
                module_style: match style.to_ascii_lowercase().as_str() {
                    "rounded" => wandel_core::QrModuleStyle::Rounded,
                    "dots" | "dot" => wandel_core::QrModuleStyle::Dots,
                    "diamond" => wandel_core::QrModuleStyle::Diamond,
                    _ => wandel_core::QrModuleStyle::Square,
                },
                eye_style: match eye.to_ascii_lowercase().as_str() {
                    "rounded" => wandel_core::QrEyeStyle::Rounded,
                    "circle" | "dots" => wandel_core::QrEyeStyle::Circle,
                    _ => wandel_core::QrEyeStyle::Square,
                },
                ec_level: match ec.to_ascii_lowercase().as_str() {
                    "l" | "low" => wandel_core::QrErrorCorrection::Low,
                    "q" | "quartile" => wandel_core::QrErrorCorrection::Quartile,
                    "h" | "high" => wandel_core::QrErrorCorrection::High,
                    _ => wandel_core::QrErrorCorrection::Medium,
                },
                margin_modules: margin.clamp(1, 8),
                logo_path: logo,
                logo_scale_percent: logo_scale.clamp(10.0, 28.0),
                frame_label: frame,
            };
            match wandel_core::save_styled_qr(&content, &opts, size, &output) {
                Ok(bytes) => println!(
                    "Generated QR code -> {} ({:.1} KB)",
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("QR generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::QrScan { input } => match wandel_core::decode_qr_codes(&input) {
            Ok(found) if found.is_empty() => {
                println!("No QR codes detected in {}", input.display());
            }
            Ok(found) => {
                for (i, qr) in found.iter().enumerate() {
                    println!("[{}] ({}) {}", i + 1, qr.kind, qr.content);
                }
            }
            Err(e) => {
                eprintln!("QR scan failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::QrBatch {
            input,
            output_dir,
            format,
            size,
            dark,
            light,
            gradient,
            style,
            eye,
            logo,
            frame,
        } => {
            let raw = match std::fs::read_to_string(&input) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to read '{}': {}", input.display(), e);
                    std::process::exit(1);
                }
            };
            let entries: Vec<(String, String)> = raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .enumerate()
                .map(|(i, line)| {
                    if let Some((lbl, val)) = line.split_once(',') {
                        (lbl.trim().to_string(), val.trim().to_string())
                    } else {
                        (format!("qr_{:03}", i + 1), line.to_string())
                    }
                })
                .collect();
            let opts = wandel_core::QrOptions {
                dark_hex: dark,
                light_hex: light,
                gradient_hex: gradient,
                module_style: match style.to_ascii_lowercase().as_str() {
                    "rounded" => wandel_core::QrModuleStyle::Rounded,
                    "dots" | "dot" => wandel_core::QrModuleStyle::Dots,
                    "diamond" => wandel_core::QrModuleStyle::Diamond,
                    _ => wandel_core::QrModuleStyle::Square,
                },
                eye_style: match eye.to_ascii_lowercase().as_str() {
                    "rounded" => wandel_core::QrEyeStyle::Rounded,
                    "circle" => wandel_core::QrEyeStyle::Circle,
                    _ => wandel_core::QrEyeStyle::Square,
                },
                logo_path: logo,
                frame_label: frame,
                ..Default::default()
            };
            match wandel_core::generate_qr_batch(&entries, &opts, size, &format, &output_dir) {
                Ok(files) => println!(
                    "Generated {} QR code(s) in {}",
                    files.len(),
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("QR batch generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::AudioMerge { inputs, output } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match merge_audio(&inputs, &output, &VideoSettings::default(), ffmpeg_bin) {
                Ok(bytes) => println!(
                    "Merged {} audio file(s) -> {} ({:.1} KB)",
                    inputs.len(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Audio merge failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Storyboard {
            input,
            output,
            frames,
            cols,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match create_video_storyboard(
                &input,
                &output,
                frames,
                cols,
                ffmpeg_bin,
                ffprobe.as_deref(),
            ) {
                Ok(bytes) => println!(
                    "Created storyboard ({} frames) -> {} ({:.1} KB)",
                    frames,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Storyboard failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::DataUrl { input, to, quality } => {
            let fmt = ImageFormat::from_extension(&to).unwrap_or(ImageFormat::Webp);
            let settings = ImageSettings {
                format: fmt,
                quality,
                ..Default::default()
            };
            match export_image_data_url(&input, &settings, ffmpeg.as_deref()) {
                Ok(exp) => println!("{}", exp.data_url),
                Err(e) => {
                    eprintln!("Data URL export failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Srcset {
            input,
            output_dir,
            to,
            quality,
        } => {
            let fmt = ImageFormat::from_extension(&to).unwrap_or(ImageFormat::Webp);
            let settings = ImageSettings {
                format: fmt,
                quality,
                ..Default::default()
            };
            match generate_responsive_set(&input, &output_dir, &settings, ffmpeg.as_deref()) {
                Ok(res) => {
                    println!(
                        "Generated {} responsive files in {}\n\n{}",
                        res.files.len(),
                        output_dir.display(),
                        res.html_snippet
                    );
                }
                Err(e) => {
                    eprintln!("Srcset generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfRotate {
            input,
            output,
            degrees,
            pages,
        } => match rotate_pdf_pages(&input, &output, degrees, pages.as_deref()) {
            Ok(bytes) => println!(
                "Rotated PDF ({}°) -> {} ({:.1} KB)",
                degrees % 360,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF rotate failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfReorder {
            input,
            output,
            pages,
        } => match reorder_pdf_pages(&input, &output, &pages) {
            Ok(bytes) => println!(
                "Reordered PDF (pages {}) -> {} ({:.1} KB)",
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF reorder failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Compare {
            first,
            second,
            output,
            vertical,
            left_label,
            right_label,
        } => {
            let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("png");
            let fmt = ImageFormat::from_extension(ext).unwrap_or(ImageFormat::Png);
            let opts = ComparisonOptions {
                vertical,
                left_label: if left_label.is_empty() {
                    None
                } else {
                    Some(left_label)
                },
                right_label: if right_label.is_empty() {
                    None
                } else {
                    Some(right_label)
                },
                ..Default::default()
            };
            let img_settings = ImageSettings {
                format: fmt,
                ..Default::default()
            };
            match create_comparison_image(
                &first,
                &second,
                &output,
                &opts,
                &img_settings,
                ffmpeg.as_deref(),
            ) {
                Ok(bytes) => println!(
                    "Created comparison collage -> {} ({:.1} KB)",
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Compare failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Frames {
            input,
            output_dir,
            fps,
            to,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match extract_video_frames(&input, &output_dir, fps, &to, ffmpeg_bin) {
                Ok(files) => println!(
                    "Extracted {} frame(s) at {:.2} fps -> {}",
                    files.len(),
                    fps,
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("Frame extraction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Waveform {
            input,
            output,
            width,
            height,
            color,
            bg,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match create_audio_waveform(&input, &output, width, height, &color, &bg, ffmpeg_bin) {
                Ok(bytes) => println!(
                    "Generated audio waveform -> {} ({:.1} KB)",
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Waveform generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Slideshow {
            inputs,
            output,
            seconds,
            width,
            height,
            audio,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match create_slideshow_video(
                &inputs,
                &output,
                seconds,
                width,
                height,
                audio.as_deref(),
                ffmpeg_bin,
            ) {
                Ok(bytes) => println!(
                    "Created slideshow ({} slides) -> {} ({:.1} KB)",
                    inputs.len(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Slideshow failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfStamp {
            input,
            output,
            text,
        } => match stamp_pdf_text(&input, &output, &text) {
            Ok(bytes) => println!(
                "Stamped PDF ('{}') -> {} ({:.1} KB)",
                text,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF stamp failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Slice {
            input,
            output_dir,
            cols,
            rows,
            to,
        } => {
            let fmt = ImageFormat::from_extension(&to).unwrap_or(ImageFormat::Png);
            let img_settings = ImageSettings {
                format: fmt,
                ..Default::default()
            };
            match split_image_grid(
                &input,
                &output_dir,
                cols,
                rows,
                &img_settings,
                ffmpeg.as_deref(),
            ) {
                Ok(files) => println!(
                    "Sliced image into {} tile(s) ({}x{}) -> {}",
                    files.len(),
                    cols,
                    rows,
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("Image slice failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfNumber {
            input,
            output,
            format,
        } => match number_pdf_pages(&input, &output, &format) {
            Ok(bytes) => println!(
                "Numbered PDF -> {} ({:.1} KB)",
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF numbering failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Sprite {
            inputs,
            output,
            padding,
        } => {
            let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("png");
            let fmt = ImageFormat::from_extension(ext).unwrap_or(ImageFormat::Png);
            let img_settings = ImageSettings {
                format: fmt,
                ..Default::default()
            };
            match create_sprite_sheet(&inputs, &output, padding, &img_settings, ffmpeg.as_deref()) {
                Ok(res) => println!(
                    "Packed {} sprites ({}x{}) -> {} + {}",
                    res.count, res.width, res.height, res.image_path, res.css_path
                ),
                Err(e) => {
                    eprintln!("Sprite sheet failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfImages { input, output_dir } => {
            match extract_pdf_images(&input, &output_dir) {
                Ok(files) => println!(
                    "Extracted {} embedded image(s) -> {}",
                    files.len(),
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("PDF image extraction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Audiogram {
            input,
            cover,
            output,
            width,
            height,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match create_podcast_video(&input, &cover, &output, width, height, ffmpeg_bin) {
                Ok(bytes) => println!(
                    "Created audiogram MP4 -> {} ({:.1} KB)",
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Audiogram failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::SplitMedia {
            input,
            output_dir,
            seconds,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match split_media_segments(&input, &output_dir, seconds, ffmpeg_bin) {
                Ok(parts) => println!(
                    "Split into {} segment(s) ({:.1}s each) -> {}",
                    parts.len(),
                    seconds,
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("Media split failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfClean { input, output } => match scrub_pdf_metadata(&input, &output) {
            Ok(bytes) => println!(
                "Scrubbed PDF metadata -> {} ({:.1} KB)",
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF clean failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfText { input, output } => {
            if let Some(out) = output {
                match wandel_core::export_pdf_text_file(&input, &out) {
                    Ok((pages, bytes)) => println!(
                        "Extracted text from {} page(s) -> {} ({:.1} KB)",
                        pages,
                        out.display(),
                        bytes as f64 / 1024.0
                    ),
                    Err(e) => {
                        eprintln!("PDF text extraction failed: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                match wandel_core::extract_pdf_text(&input) {
                    Ok(pages) => {
                        for (num, text) in pages {
                            println!("--- Page {} ---\n{}\n", num, text);
                        }
                    }
                    Err(e) => {
                        eprintln!("PDF text extraction failed: {}", e);
                        std::process::exit(1);
                    }
                }
            }
        }
        Commands::SocialKit {
            input,
            output_dir,
            to,
        } => {
            let fmt = ImageFormat::from_extension(&to.to_ascii_lowercase())
                .filter(|f| f.can_encode())
                .unwrap_or(ImageFormat::Jpg);
            match wandel_core::generate_social_kit(&input, &output_dir, fmt, ffmpeg.as_deref()) {
                Ok(files) => println!(
                    "Generated {} social media assets in {}",
                    files.len(),
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("Social kit generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Poster { input, output, at } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match wandel_core::extract_video_poster(&input, &output, at, ffmpeg_bin) {
                Ok(bytes) => println!(
                    "Extracted video poster at {:.2}s -> {} ({:.1} KB)",
                    at,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Poster extraction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfDark { input, output, dpi } => {
            match wandel_core::convert_pdf_dark_mode(&input, &output, dpi) {
                Ok(bytes) => println!(
                    "Converted PDF to dark mode ({} DPI) -> {} ({:.1} KB)",
                    dpi,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Dark-mode PDF conversion failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::MakeGif {
            inputs,
            output,
            delay_ms,
            max_width,
        } => {
            match wandel_core::create_animated_gif(
                &inputs,
                &output,
                delay_ms,
                max_width,
                ffmpeg.as_deref(),
            ) {
                Ok(bytes) => println!(
                    "Created animated GIF ({} frames, {}ms) -> {} ({:.1} KB)",
                    inputs.len(),
                    delay_ms,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Animated GIF creation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::GifFrames {
            input,
            output_dir,
            to,
        } => {
            let fmt = ImageFormat::from_extension(&to.to_ascii_lowercase())
                .filter(|f| f.can_encode())
                .unwrap_or(ImageFormat::Png);
            match wandel_core::extract_gif_frames(&input, &output_dir, fmt) {
                Ok(files) => println!(
                    "Extracted {} GIF frame(s) -> {}",
                    files.len(),
                    output_dir.display()
                ),
                Err(e) => {
                    eprintln!("GIF frame extraction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfMd { input, output } => {
            if let Some(out) = output {
                match wandel_core::export_pdf_markdown_file(&input, &out) {
                    Ok((pages, bytes)) => println!(
                        "Exported {} PDF page(s) to Markdown -> {} ({:.1} KB)",
                        pages,
                        out.display(),
                        bytes as f64 / 1024.0
                    ),
                    Err(e) => {
                        eprintln!("PDF Markdown export failed: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                match wandel_core::extract_pdf_text(&input) {
                    Ok(pages) => {
                        let title = input
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Document");
                        println!("# {}\n", title);
                        for (num, text) in pages {
                            println!("## Page {}\n\n{}\n", num, text);
                        }
                    }
                    Err(e) => {
                        eprintln!("PDF Markdown export failed: {}", e);
                        std::process::exit(1);
                    }
                }
            }
        }
        Commands::Pdf2up { input, output, dpi } => {
            match wandel_core::convert_pdf_two_up(&input, &output, dpi) {
                Ok((sheets, bytes)) => println!(
                    "Created 2-Up PDF ({} sheets, {} DPI) -> {} ({:.1} KB)",
                    sheets,
                    dpi,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("2-Up PDF imposition failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Stitch {
            inputs,
            output,
            direction,
            gap,
            bg,
        } => {
            let vertical = !direction.eq_ignore_ascii_case("horizontal");
            let ext = output
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png")
                .to_ascii_lowercase();
            let fmt = ImageFormat::from_extension(&ext)
                .filter(|f| f.can_encode())
                .unwrap_or(ImageFormat::Png);
            let settings = ImageSettings {
                format: fmt,
                quality: 88,
                ..Default::default()
            };
            match wandel_core::stitch_images(
                &inputs,
                &output,
                vertical,
                gap,
                &bg,
                &settings,
                ffmpeg.as_deref(),
            ) {
                Ok(bytes) => println!(
                    "Stitched {} images ({}) -> {} ({:.1} KB)",
                    inputs.len(),
                    if vertical { "vertical" } else { "horizontal" },
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Image stitch failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfMeta {
            input,
            output,
            title,
            author,
            subject,
            keywords,
        } => match wandel_core::set_pdf_metadata(
            &input,
            &output,
            title.as_deref(),
            author.as_deref(),
            subject.as_deref(),
            keywords.as_deref(),
        ) {
            Ok(bytes) => println!(
                "Updated PDF metadata -> {} ({:.1} KB)",
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF metadata update failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Lqip { input, width } => {
            match wandel_core::generate_lqip(&input, width, ffmpeg.as_deref()) {
                Ok(exp) => {
                    println!("{}", exp.data_url);
                    eprintln!(
                        "LQIP generated ({}x{}, {} bytes)",
                        exp.width, exp.height, exp.bytes
                    );
                }
                Err(e) => {
                    eprintln!("LQIP generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfDeblank {
            input,
            output,
            threshold,
        } => match wandel_core::remove_blank_pdf_pages(&input, &output, threshold) {
            Ok((kept, removed, bytes)) => println!(
                "Removed {} blank page(s), kept {} -> {} ({:.1} KB)",
                removed,
                kept,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF deblank failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Diff {
            first,
            second,
            output,
            threshold,
        } => match wandel_core::create_pixel_diff(
            &first,
            &second,
            &output,
            threshold,
            ffmpeg.as_deref(),
        ) {
            Ok(res) => println!(
                "Pixel diff ({}x{}): {} / {} pixels changed ({:.2}%) -> {}",
                res.width,
                res.height,
                res.changed_pixels,
                res.total_pixels,
                res.diff_percent,
                res.output_path
            ),
            Err(e) => {
                eprintln!("Pixel diff failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfGrep {
            query,
            inputs,
            case_sensitive,
        } => {
            let mut total_matches = 0usize;
            for path in &inputs {
                match wandel_core::search_pdf_text(path, &query, case_sensitive) {
                    Ok(matches) => {
                        for m in matches {
                            total_matches += m.occurrences;
                            println!(
                                "{}:p{} ({}x): {}",
                                path.display(),
                                m.page,
                                m.occurrences,
                                m.snippet
                            );
                        }
                    }
                    Err(e) => {
                        eprintln!("PDF search failed on {}: {}", path.display(), e);
                    }
                }
            }
            if total_matches == 0 {
                println!("No matches found for '{}'.", query);
            }
        }
        Commands::PdfInterleave {
            odd,
            even,
            output,
            reverse_even,
        } => match wandel_core::interleave_pdfs(&odd, &even, reverse_even, &output) {
            Ok((pages, bytes)) => println!(
                "Interleaved {} page(s) -> {} ({:.1} KB)",
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF interleave failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfCrop {
            input,
            output,
            margin_pt,
        } => match wandel_core::crop_pdf_margins(&input, &output, margin_pt) {
            Ok((pages, bytes)) => println!(
                "Cropped margins on {} page(s) -> {} ({:.1} KB)",
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF margin crop failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfBooklet { input, output, dpi } => {
            match wandel_core::create_booklet_pdf(&input, &output, dpi) {
                Ok((sheets, bytes)) => println!(
                    "Created booklet ({} 2-up sheets) -> {} ({:.1} KB)",
                    sheets,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF booklet imposition failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfNormalize {
            input,
            output,
            size,
            dpi,
        } => {
            let fit = if size.eq_ignore_ascii_case("letter") {
                PdfPageFit::Letter
            } else {
                PdfPageFit::A4
            };
            match wandel_core::normalize_pdf_pages(&input, &output, fit, dpi) {
                Ok((pages, bytes)) => println!(
                    "Normalized {} PDF page(s) to {} -> {} ({:.1} KB)",
                    pages,
                    size.to_ascii_uppercase(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF page normalization failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfPoster {
            input,
            output,
            cols,
            rows,
            dpi,
        } => match wandel_core::tile_pdf_poster(&input, &output, cols, rows, dpi) {
            Ok((tiles, bytes)) => println!(
                "Tiled PDF into {} poster page(s) ({}x{}) -> {} ({:.1} KB)",
                tiles,
                cols,
                rows,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF poster tiling failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfHeaderFooter {
            input,
            output,
            header,
            footer,
        } => match wandel_core::stamp_pdf_header_footer(
            &input,
            &output,
            header.as_deref(),
            footer.as_deref(),
        ) {
            Ok((pages, bytes)) => println!(
                "Stamped header/footer on {} page(s) -> {} ({:.1} KB)",
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF header/footer stamping failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfGrayscale {
            input,
            output,
            dpi,
            quality,
        } => match wandel_core::convert_pdf_grayscale(&input, &output, dpi, quality) {
            Ok((pages, bytes)) => println!(
                "Converted {} PDF page(s) to DeviceGray -> {} ({:.1} KB)",
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF grayscale conversion failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfBates {
            input,
            output,
            prefix,
            start,
            digits,
        } => match wandel_core::bates_number_pdf(&input, &output, &prefix, start, digits) {
            Ok((pages, bytes)) => println!(
                "Bates-numbered {} PDF page(s) ({}{:0width$}..) -> {} ({:.1} KB)",
                pages,
                prefix,
                start,
                output.display(),
                bytes as f64 / 1024.0,
                width = digits.clamp(1, 12)
            ),
            Err(e) => {
                eprintln!("PDF Bates numbering failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfStampLogo {
            input,
            logo,
            output,
            scale,
            pos,
        } => {
            let position = match pos.to_ascii_lowercase().as_str() {
                "top-left" | "top_left" | "tl" => wandel_core::WatermarkPosition::TopLeft,
                "top-right" | "top_right" | "tr" => wandel_core::WatermarkPosition::TopRight,
                "center" | "c" => wandel_core::WatermarkPosition::Center,
                "bottom-left" | "bottom_left" | "bl" => wandel_core::WatermarkPosition::BottomLeft,
                _ => wandel_core::WatermarkPosition::BottomRight,
            };
            match wandel_core::stamp_pdf_image(&input, &logo, &output, scale, position) {
                Ok((pages, bytes)) => println!(
                    "Stamped logo onto {} PDF page(s) -> {} ({:.1} KB)",
                    pages,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF logo stamping failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfMargins {
            input,
            output,
            left,
            right,
            top,
            bottom,
        } => match wandel_core::add_pdf_margins(&input, &output, left, right, top, bottom) {
            Ok((pages, bytes)) => println!(
                "Added margins (L:{:.0} R:{:.0} T:{:.0} B:{:.0} pt) to {} PDF page(s) -> {} ({:.1} KB)",
                left,
                right,
                top,
                bottom,
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF margin expansion failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfStampQr {
            input,
            text,
            output,
            size_pt,
            pos,
        } => {
            let position = match pos.to_ascii_lowercase().as_str() {
                "top-left" | "top_left" | "tl" => wandel_core::WatermarkPosition::TopLeft,
                "top-right" | "top_right" | "tr" => wandel_core::WatermarkPosition::TopRight,
                "center" | "c" => wandel_core::WatermarkPosition::Center,
                "bottom-left" | "bottom_left" | "bl" => wandel_core::WatermarkPosition::BottomLeft,
                _ => wandel_core::WatermarkPosition::BottomRight,
            };
            match wandel_core::stamp_pdf_qr(&input, &output, &text, size_pt, position) {
                Ok((pages, bytes)) => println!(
                    "Stamped QR code onto {} PDF page(s) -> {} ({:.1} KB)",
                    pages,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF QR stamping failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfStripAnnots { input, output } => {
            match wandel_core::strip_pdf_annotations(&input, &output) {
                Ok((pages, removed, bytes)) => println!(
                    "Stripped {} annotation(s) across {} PDF page(s) -> {} ({:.1} KB)",
                    removed,
                    pages,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF annotation stripping failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfCropBox {
            input,
            output,
            crop_box,
        } => {
            let parts: Vec<f32> = crop_box
                .split(',')
                .filter_map(|s| s.trim().parse::<f32>().ok())
                .collect();
            if parts.len() != 4 {
                eprintln!(
                    "Invalid --box '{}'. Expected 4 comma-separated floats 'x,y,width,height' in 0..1.",
                    crop_box
                );
                std::process::exit(1);
            }
            match wandel_core::crop_pdf_box(
                &input, &output, parts[0], parts[1], parts[2], parts[3],
            ) {
                Ok((pages, bytes)) => println!(
                    "Cropped {} PDF page(s) to box ({:.2},{:.2},{:.2},{:.2}) -> {} ({:.1} KB)",
                    pages,
                    parts[0],
                    parts[1],
                    parts[2],
                    parts[3],
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF region crop failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfSplitOddEven { input, odd, even } => {
            match wandel_core::split_pdf_odd_even(&input, &odd, &even) {
                Ok((odd_n, even_n, odd_b, even_b)) => println!(
                    "Split PDF -> {} odd page(s) ({:.1} KB) at {} and {} even page(s) ({:.1} KB) at {}",
                    odd_n,
                    odd_b as f64 / 1024.0,
                    odd.display(),
                    even_n,
                    even_b as f64 / 1024.0,
                    even.display()
                ),
                Err(e) => {
                    eprintln!("PDF odd/even split failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfDuplicate {
            input,
            output,
            copies,
            uncollated,
        } => match wandel_core::duplicate_pdf_pages(&input, &output, copies, !uncollated) {
            Ok((pages, bytes)) => println!(
                "Duplicated PDF ({}x {}) -> {} page(s) at {} ({:.1} KB)",
                copies.clamp(2, 10),
                if uncollated { "uncollated" } else { "collated" },
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF page duplication failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfSplitChunks {
            input,
            output_dir,
            pages_per_chunk,
        } => match wandel_core::split_pdf_chunks(&input, &output_dir, pages_per_chunk) {
            Ok(parts) => println!(
                "Split PDF into {} chunk(s) ({} pages/chunk) in {}",
                parts.len(),
                pages_per_chunk.max(1),
                output_dir.display()
            ),
            Err(e) => {
                eprintln!("PDF chunk split failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::Pdf4up { input, output, dpi } => {
            match wandel_core::convert_pdf_four_up(&input, &output, dpi) {
                Ok((sheets, bytes)) => println!(
                    "Created 4-Up PDF ({} sheet(s)) -> {} ({:.1} KB)",
                    sheets,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF 4-Up imposition failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::SrtConvert {
            input,
            output,
            offset,
        } => match wandel_core::parse_subtitle_file(&input, offset)
            .and_then(|cues| wandel_core::save_subtitle_file(&cues, &output))
        {
            Ok(count) => println!(
                "Converted {} subtitle cue(s) (offset {:+.2}s) -> {}",
                count,
                offset,
                output.display()
            ),
            Err(e) => {
                eprintln!("Subtitle conversion failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::SrtFromText {
            input,
            output,
            duration,
            max_chars,
        } => {
            let script = match std::fs::read_to_string(&input) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to read script '{}': {}", input.display(), e);
                    std::process::exit(1);
                }
            };
            let cues = wandel_core::generate_srt_from_text(&script, duration, max_chars);
            match wandel_core::save_subtitle_file(&cues, &output) {
                Ok(count) => println!(
                    "Generated {} timed subtitle cue(s) ({:.1}s) -> {}",
                    count,
                    duration,
                    output.display()
                ),
                Err(e) => {
                    eprintln!("Failed to write subtitles: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfInsertBlanks {
            input,
            output,
            after_every,
        } => match wandel_core::insert_blank_pdf_pages(&input, &output, after_every) {
            Ok((pages, bytes)) => println!(
                "Inserted blank pages (every {}) -> {} total pages at {} ({:.1} KB)",
                after_every.max(1),
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF blank page insertion failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfCover {
            input,
            output,
            title,
            subtitle,
            author,
        } => match wandel_core::add_pdf_cover_page(
            &input,
            &output,
            &title,
            subtitle.as_deref(),
            author.as_deref(),
        ) {
            Ok((pages, bytes)) => println!(
                "Added vector cover page -> {} total pages at {} ({:.1} KB)",
                pages,
                output.display(),
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF cover page failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::PdfLongImage {
            input,
            output,
            dpi,
            gap,
        } => match wandel_core::convert_pdf_to_long_image(&input, &output, dpi, gap) {
            Ok((pages, w, h, bytes)) => println!(
                "Exported {}-page PDF -> {} ({}x{}, {:.1} KB)",
                pages,
                output.display(),
                w,
                h,
                bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF long image failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::QrSheet {
            input,
            output,
            cols,
            rows,
            dark,
            light,
            gradient,
            style,
            eye,
            logo,
            frame,
        } => {
            let raw = match std::fs::read_to_string(&input) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to read '{}': {}", input.display(), e);
                    std::process::exit(1);
                }
            };
            let entries: Vec<(String, String)> = raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .enumerate()
                .map(|(i, line)| {
                    if let Some((lbl, val)) = line.split_once(',') {
                        (lbl.trim().to_string(), val.trim().to_string())
                    } else {
                        (format!("QR {:02}", i + 1), line.to_string())
                    }
                })
                .collect();
            let opts = wandel_core::QrOptions {
                dark_hex: dark,
                light_hex: light,
                gradient_hex: gradient,
                module_style: match style.to_ascii_lowercase().as_str() {
                    "rounded" => wandel_core::QrModuleStyle::Rounded,
                    "dots" | "dot" => wandel_core::QrModuleStyle::Dots,
                    "diamond" => wandel_core::QrModuleStyle::Diamond,
                    _ => wandel_core::QrModuleStyle::Square,
                },
                eye_style: match eye.to_ascii_lowercase().as_str() {
                    "rounded" => wandel_core::QrEyeStyle::Rounded,
                    "circle" => wandel_core::QrEyeStyle::Circle,
                    _ => wandel_core::QrEyeStyle::Square,
                },
                logo_path: logo,
                frame_label: frame,
                ..Default::default()
            };
            match wandel_core::generate_qr_sheet_pdf(&entries, &opts, cols, rows, &output) {
                Ok((sheets, bytes)) => println!(
                    "Generated {}-page printable QR sheet ({} codes) -> {} ({:.1} KB)",
                    sheets,
                    entries.len(),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("QR sheet generation failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoCompare {
            first,
            second,
            output,
            vertical,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            match wandel_core::create_comparison_video(
                &first,
                &second,
                &output,
                vertical,
                ffmpeg_bin,
            ) {
                Ok(bytes) => println!(
                    "Created {} video comparison -> {} ({:.1} KB)",
                    if vertical { "vertical" } else { "side-by-side" },
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Video comparison failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoPip {
            main,
            overlay,
            output,
            pos,
            scale,
            margin,
        } => {
            let Some(ffmpeg_bin) = ffmpeg.as_deref() else {
                eprintln!("FFmpeg not found in PATH");
                std::process::exit(1);
            };
            let position = match pos.to_ascii_lowercase().as_str() {
                "top_left" => wandel_core::WatermarkPosition::TopLeft,
                "top_center" => wandel_core::WatermarkPosition::TopCenter,
                "top_right" => wandel_core::WatermarkPosition::TopRight,
                "middle_left" => wandel_core::WatermarkPosition::MiddleLeft,
                "center" => wandel_core::WatermarkPosition::Center,
                "middle_right" => wandel_core::WatermarkPosition::MiddleRight,
                "bottom_left" => wandel_core::WatermarkPosition::BottomLeft,
                "bottom_center" => wandel_core::WatermarkPosition::BottomCenter,
                _ => wandel_core::WatermarkPosition::BottomRight,
            };
            match wandel_core::create_pip_video(
                &main,
                &overlay,
                &output,
                position,
                scale,
                margin,
                ffmpeg_bin,
            ) {
                Ok(bytes) => println!(
                    "Created Picture-in-Picture video -> {} ({:.1} KB)",
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Video PiP failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfQrScan { input, dpi } => match wandel_core::scan_pdf_qr_codes(&input, dpi) {
            Ok(hits) if hits.is_empty() => {
                println!("No QR codes detected in {}", input.display());
            }
            Ok(hits) => {
                for h in &hits {
                    println!("[Page {}] ({}) {}", h.page, h.kind, h.content);
                }
            }
            Err(e) => {
                eprintln!("PDF QR scan failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::VideoGrid {
            inputs,
            output,
            tile_width,
            tile_height,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            match wandel_core::create_video_grid(&inputs, &output, tile_width, tile_height, ff) {
                Ok(bytes) => println!(
                    "Created {}x video grid -> {} ({:.1} KB)",
                    inputs.len().min(4),
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Video grid failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfDiff {
            first,
            second,
            output,
            dpi,
            threshold,
        } => match wandel_core::compare_pdfs(&first, &second, &output, dpi, threshold) {
            Ok(res) => println!(
                "Compared {} page(s) ({} changed, max {:.2}% diff) -> {} ({:.1} KB)",
                res.pages.len(),
                res.changed_pages,
                res.max_diff_percent,
                output.display(),
                res.output_bytes as f64 / 1024.0
            ),
            Err(e) => {
                eprintln!("PDF visual diff failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::VideoXfade {
            inputs,
            output,
            transition,
            duration,
            width,
            height,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            match wandel_core::create_crossfade_video(
                &inputs,
                &output,
                &transition,
                duration,
                width,
                height,
                ff,
                ffprobe.as_deref(),
            ) {
                Ok(bytes) => println!(
                    "Crossfade-merged {} clip(s) ({}) -> {} ({:.1} KB)",
                    inputs.len(),
                    transition,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Crossfade merge failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfRedact {
            input,
            output,
            boxes,
            pages,
            dpi,
        } => {
            let mut parsed = Vec::new();
            for spec in &boxes {
                let parts: Vec<f32> = spec
                    .split(',')
                    .filter_map(|s| s.trim().parse::<f32>().ok())
                    .collect();
                if parts.len() != 4 {
                    eprintln!("Invalid --box '{}': expected x,y,w,h (0.0..=1.0)", spec);
                    std::process::exit(1);
                }
                parsed.push(wandel_core::NormalizedCrop {
                    x: parts[0],
                    y: parts[1],
                    width: parts[2],
                    height: parts[3],
                });
            }
            match wandel_core::redact_pdf_boxes(&input, &output, &parsed, &pages, dpi) {
                Ok((count, bytes)) => println!(
                    "Irreversibly redacted {} page(s) -> {} ({:.1} KB)",
                    count,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF redaction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::AudioTagsRead { inputs, json } => {
            let infos = wandel_core::read_audio_tags_batch(&inputs);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&infos).unwrap_or_else(|_| "[]".into())
                );
            } else {
                for info in &infos {
                    println!(
                        "{} [{}] | Track: {} | Artist: {} | Album: {} | Title: {} | Year: {} | Cover: {}",
                        info.file_name,
                        info.format,
                        info.track_number
                            .map(|t| t.to_string())
                            .unwrap_or_else(|| "-".into()),
                        info.artist.as_deref().unwrap_or("-"),
                        info.album.as_deref().unwrap_or("-"),
                        info.title.as_deref().unwrap_or("-"),
                        info.year
                            .map(|y| y.to_string())
                            .unwrap_or_else(|| "-".into()),
                        if info.has_cover { "Yes" } else { "No" }
                    );
                }
            }
        }
        Commands::AudioTagsWrite {
            inputs,
            title,
            artist,
            album,
            album_artist,
            year,
            genre,
            track,
            track_total,
            disc,
            disc_total,
            composer,
            comment,
            bpm,
            lyrics,
            copyright,
            encoded_by,
            custom_tags,
            cover,
            clear_cover,
            auto_number,
            case,
            strip,
        } => {
            if strip {
                let res = wandel_core::strip_audio_tags_batch(&inputs);
                println!(
                    "Stripped tags from {} file(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            } else {
                use wandel_core::{
                    AudioTagPatch, AutoNumberOptions, CoverPatch, CustomMetadataTag, FieldPatch,
                    TagTextTransform,
                };
                let parsed_custom: Vec<CustomMetadataTag> = custom_tags
                    .iter()
                    .filter_map(|s| s.split_once('='))
                    .map(|(k, v)| CustomMetadataTag {
                        key: k.trim().to_string(),
                        value: v.trim().to_string(),
                    })
                    .filter(|t| !t.key.is_empty() && !t.value.is_empty())
                    .collect();
                let patch = AudioTagPatch {
                    title: title.map_or(FieldPatch::Keep, FieldPatch::Set),
                    artist: artist.map_or(FieldPatch::Keep, FieldPatch::Set),
                    album: album.map_or(FieldPatch::Keep, FieldPatch::Set),
                    album_artist: album_artist.map_or(FieldPatch::Keep, FieldPatch::Set),
                    year: year.map_or(FieldPatch::Keep, FieldPatch::Set),
                    track_number: track.map_or(FieldPatch::Keep, FieldPatch::Set),
                    track_total: track_total.map_or(FieldPatch::Keep, FieldPatch::Set),
                    disc_number: disc.map_or(FieldPatch::Keep, FieldPatch::Set),
                    disc_total: disc_total.map_or(FieldPatch::Keep, FieldPatch::Set),
                    genre: genre.map_or(FieldPatch::Keep, FieldPatch::Set),
                    composer: composer.map_or(FieldPatch::Keep, FieldPatch::Set),
                    comment: comment.map_or(FieldPatch::Keep, FieldPatch::Set),
                    bpm: bpm.map_or(FieldPatch::Keep, FieldPatch::Set),
                    lyrics: lyrics.map_or(FieldPatch::Keep, FieldPatch::Set),
                    copyright: copyright.map_or(FieldPatch::Keep, FieldPatch::Set),
                    encoded_by: encoded_by.map_or(FieldPatch::Keep, FieldPatch::Set),
                    custom_tags: if parsed_custom.is_empty() {
                        FieldPatch::Keep
                    } else {
                        FieldPatch::Set(parsed_custom)
                    },
                    cover: if clear_cover {
                        CoverPatch::Clear
                    } else if let Some(cp) = cover {
                        CoverPatch::SetPath(cp)
                    } else {
                        CoverPatch::Keep
                    },
                    text_transform: match case.as_deref().map(str::to_ascii_lowercase).as_deref() {
                        Some("title" | "title_case") => TagTextTransform::TitleCase,
                        Some("upper" | "uppercase") => TagTextTransform::Uppercase,
                        Some("lower" | "lowercase") => TagTextTransform::Lowercase,
                        Some("trim") => TagTextTransform::Trim,
                        Some("underscores" | "underscores_to_spaces") => {
                            TagTextTransform::UnderscoresToSpaces
                        }
                        _ => TagTextTransform::None,
                    },
                };
                let auto_opt = if auto_number {
                    Some(AutoNumberOptions::default())
                } else {
                    None
                };
                let res =
                    wandel_core::write_audio_tags_batch(&inputs, &patch, auto_opt.as_ref());
                println!(
                    "Updated audio tags on {} file(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            }
        }
        Commands::AudioTagsFromName {
            inputs,
            pattern,
            dry_run,
        } => {
            if dry_run {
                match wandel_core::preview_tags_from_filenames(&inputs, &pattern) {
                    Ok(list) => {
                        for p in &list {
                            println!(
                                "{} -> matched={} track={:?} artist={:?} title={:?}",
                                p.file_name, p.matched, p.track_number, p.artist, p.title
                            );
                        }
                    }
                    Err(e) => {
                        eprintln!("Preview failed: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                match wandel_core::apply_tags_from_filenames(&inputs, &pattern) {
                    Ok(res) => {
                        println!(
                            "Applied filename tags to {} file(s) ({} failed)",
                            res.updated,
                            res.failed.len()
                        );
                    }
                    Err(e) => {
                        eprintln!("Tag from filename failed: {}", e);
                        std::process::exit(1);
                    }
                }
            }
        }
        Commands::AudioRenameFromTags {
            inputs,
            pattern,
            dry_run,
        } => {
            if dry_run {
                match wandel_core::preview_rename_from_tags(&inputs, &pattern) {
                    Ok(list) => {
                        for p in &list {
                            println!("{} -> {}", p.old_name, p.new_name);
                        }
                    }
                    Err(e) => {
                        eprintln!("Rename preview failed: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                match wandel_core::apply_rename_from_tags(&inputs, &pattern) {
                    Ok(renamed) => {
                        println!("Renamed {} audio file(s) from tags", renamed.len());
                    }
                    Err(e) => {
                        eprintln!("Rename from tags failed: {}", e);
                        std::process::exit(1);
                    }
                }
            }
        }
        Commands::AudioTagsExport { inputs, output } => {
            match wandel_core::export_audio_tags_csv(&inputs, &output) {
                Ok((count, bytes)) => println!(
                    "Exported {} audio track tag(s) -> {} ({:.1} KB)",
                    count,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Audio tags CSV export failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::AudioTagsImport { csv } => match wandel_core::import_audio_tags_csv(&csv) {
            Ok(res) => {
                println!(
                    "Imported CSV tags into {} track(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("Audio tags CSV import failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::VideoTitleCard {
            title,
            output,
            subtitle,
            bg,
            accent,
            duration,
            width,
            height,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            match wandel_core::create_title_card_video(
                &title,
                subtitle.as_deref(),
                &bg,
                &accent,
                duration,
                width,
                height,
                &output,
                ff,
            ) {
                Ok(bytes) => println!(
                    "Created title card MP4 -> {} ({:.1} KB)",
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Title card video failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfLinks { input, json } => match wandel_core::extract_pdf_links(&input) {
            Ok(hits) if json => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&hits).unwrap_or_else(|_| "[]".into())
                );
            }
            Ok(hits) if hits.is_empty() => {
                println!("No links or URLs found in {}", input.display());
            }
            Ok(hits) => {
                for h in &hits {
                    println!("[Page {}] ({}) {}", h.page, h.source, h.url);
                }
            }
            Err(e) => {
                eprintln!("PDF link extraction failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::ImageMetaRead { inputs, json } => {
            let infos = wandel_core::read_image_meta_batch(&inputs);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&infos).unwrap_or_else(|_| "[]".into())
                );
            } else {
                for m in &infos {
                    println!(
                        "{} [{} {}x{}, exif={}, gps={}, xmp={}] title={:?} creator={:?} source={} ai_gen={:?} keywords={:?}",
                        m.file_name,
                        m.format,
                        m.width,
                        m.height,
                        m.has_exif,
                        m.has_gps,
                        m.has_xmp,
                        m.title,
                        m.creator,
                        m.digital_source_type.as_str(),
                        m.ai_generator,
                        m.keywords
                    );
                }
            }
        }
        Commands::ImageMetaWrite {
            inputs,
            title,
            description,
            creator,
            copyright,
            credit,
            keywords,
            rating,
            software,
            date_created,
            city,
            country,
            web_statement,
            digital_source,
            ai_generator,
            ai_model,
            ai_prompt,
            ai_seed,
            allow_ai_training,
            strip_gps,
            strip_all,
            custom_tags,
        } => {
            if strip_all {
                let res = wandel_core::strip_image_meta_batch(&inputs);
                println!(
                    "Stripped all metadata from {} image(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            } else {
                use wandel_core::{
                    CustomMetadataTag, DigitalSourceType, FieldPatch, ImageMetaPatch,
                };
                let parsed_custom: Vec<CustomMetadataTag> = custom_tags
                    .iter()
                    .filter_map(|s| s.split_once('='))
                    .map(|(k, v)| CustomMetadataTag {
                        key: k.trim().to_string(),
                        value: v.trim().to_string(),
                    })
                    .filter(|t| !t.key.is_empty() && !t.value.is_empty())
                    .collect();
                let kw_patch = match keywords {
                    None => FieldPatch::Keep,
                    Some(s) if s.trim().is_empty() => FieldPatch::Clear,
                    Some(s) => FieldPatch::Set(
                        s.split(',')
                            .map(|k| k.trim().to_string())
                            .filter(|k| !k.is_empty())
                            .collect(),
                    ),
                };
                let dst_patch = match digital_source {
                    None => FieldPatch::Keep,
                    Some(s) => FieldPatch::Set(DigitalSourceType::from_iptc_uri(&s)),
                };
                let patch = ImageMetaPatch {
                    title: title.map_or(FieldPatch::Keep, FieldPatch::Set),
                    description: description.map_or(FieldPatch::Keep, FieldPatch::Set),
                    creator: creator.map_or(FieldPatch::Keep, FieldPatch::Set),
                    copyright: copyright.map_or(FieldPatch::Keep, FieldPatch::Set),
                    credit: credit.map_or(FieldPatch::Keep, FieldPatch::Set),
                    keywords: kw_patch,
                    rating: rating.map_or(FieldPatch::Keep, |r| FieldPatch::Set(r.min(5))),
                    software: software.map_or(FieldPatch::Keep, FieldPatch::Set),
                    date_created: date_created.map_or(FieldPatch::Keep, FieldPatch::Set),
                    city: city.map_or(FieldPatch::Keep, FieldPatch::Set),
                    country: country.map_or(FieldPatch::Keep, FieldPatch::Set),
                    web_statement: web_statement.map_or(FieldPatch::Keep, FieldPatch::Set),
                    digital_source_type: dst_patch,
                    ai_generator: ai_generator.map_or(FieldPatch::Keep, FieldPatch::Set),
                    ai_model: ai_model.map_or(FieldPatch::Keep, FieldPatch::Set),
                    ai_prompt: ai_prompt.map_or(FieldPatch::Keep, FieldPatch::Set),
                    ai_seed: ai_seed.map_or(FieldPatch::Keep, FieldPatch::Set),
                    allow_ai_training: allow_ai_training.map_or(FieldPatch::Keep, FieldPatch::Set),
                    custom_tags: if parsed_custom.is_empty() {
                        FieldPatch::Keep
                    } else {
                        FieldPatch::Set(parsed_custom)
                    },
                    strip_exif_gps: strip_gps,
                };
                let res = wandel_core::write_image_meta_batch(&inputs, &patch);
                println!(
                    "Updated image metadata on {} file(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            }
        }
        Commands::ImageMetaExport { inputs, output } => {
            match wandel_core::export_image_meta_csv(&inputs, &output) {
                Ok((count, bytes)) => println!(
                    "Exported {} image metadata row(s) -> {} ({:.1} KB)",
                    count,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Image metadata CSV export failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::ImageMetaImport { csv } => match wandel_core::import_image_meta_csv(&csv) {
            Ok(res) => {
                println!(
                    "Imported CSV metadata into {} image(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("Image metadata CSV import failed: {}", e);
                std::process::exit(1);
            }
        },
        Commands::ImageAutoDetectAi { inputs } => {
            let res = wandel_core::auto_detect_and_apply_ai_meta_batch(&inputs);
            println!(
                "Auto-detected AI PNG parameters & wrote IPTC XMP on {} image(s) ({} skipped/failed)",
                res.updated,
                res.failed.len()
            );
            for (p, err) in &res.failed {
                eprintln!("  {}: {}", p, err);
            }
        }
        Commands::ImageRenameFromMeta {
            inputs,
            pattern,
            dry_run,
        } => {
            if dry_run {
                match wandel_core::preview_rename_images_from_meta(&inputs, &pattern) {
                    Ok(list) => {
                        for p in &list {
                            println!("{} -> {}", p.old_name, p.new_name);
                        }
                    }
                    Err(e) => {
                        eprintln!("Rename preview failed: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                match wandel_core::apply_rename_images_from_meta(&inputs, &pattern) {
                    Ok(renamed) => {
                        println!("Renamed {} image(s) from metadata", renamed.len());
                    }
                    Err(e) => {
                        eprintln!("Image rename failed: {}", e);
                        std::process::exit(1);
                    }
                }
            }
        }
        Commands::VideoMetaRead { inputs, json } => {
            let Some(ref fp) = ffprobe else {
                eprintln!("ffprobe not found on PATH.");
                std::process::exit(1);
            };
            let infos = wandel_core::read_video_meta_batch(&inputs, fp);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&infos).unwrap_or_else(|_| "[]".into())
                );
            } else {
                for m in &infos {
                    println!(
                        "{} [{} {}x{}, {:.1}s, {} chapter(s)] title={:?} artist={:?} source={}",
                        m.file_name,
                        m.format,
                        m.width,
                        m.height,
                        m.duration_secs,
                        m.chapters.len(),
                        m.title,
                        m.artist,
                        m.digital_source_type.as_str()
                    );
                }
            }
        }
        Commands::VideoMetaWrite {
            inputs,
            title,
            artist,
            album,
            date,
            genre,
            comment,
            description,
            copyright,
            digital_source,
            ai_generator,
            ai_model,
            ai_prompt,
            chapters_file,
            strip_all,
            custom_tags,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            if strip_all {
                let res = wandel_core::strip_video_meta_batch(&inputs, ff);
                println!(
                    "Stripped all metadata & chapters from {} video(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            } else {
                let Some(ref fp) = ffprobe else {
                    eprintln!("ffprobe not found on PATH.");
                    std::process::exit(1);
                };
                use wandel_core::{
                    CustomMetadataTag, DigitalSourceType, FieldPatch, VideoMetaPatch,
                };
                let parsed_custom: Vec<CustomMetadataTag> = custom_tags
                    .iter()
                    .filter_map(|s| s.split_once('='))
                    .map(|(k, v)| CustomMetadataTag {
                        key: k.trim().to_string(),
                        value: v.trim().to_string(),
                    })
                    .filter(|t| !t.key.is_empty() && !t.value.is_empty())
                    .collect();
                let chapters_patch = if let Some(ch_path) = chapters_file {
                    match std::fs::read_to_string(&ch_path) {
                        Ok(txt) => {
                            let dur = inputs
                                .first()
                                .and_then(|p| wandel_core::read_video_meta(p, fp).ok())
                                .map(|m| m.duration_secs)
                                .unwrap_or(60.0);
                            FieldPatch::Set(wandel_core::parse_youtube_chapters(&txt, dur))
                        }
                        Err(e) => {
                            eprintln!("Failed to read chapters file: {}", e);
                            std::process::exit(1);
                        }
                    }
                } else {
                    FieldPatch::Keep
                };
                let patch = VideoMetaPatch {
                    title: title.map_or(FieldPatch::Keep, FieldPatch::Set),
                    artist: artist.map_or(FieldPatch::Keep, FieldPatch::Set),
                    album: album.map_or(FieldPatch::Keep, FieldPatch::Set),
                    date: date.map_or(FieldPatch::Keep, FieldPatch::Set),
                    genre: genre.map_or(FieldPatch::Keep, FieldPatch::Set),
                    comment: comment.map_or(FieldPatch::Keep, FieldPatch::Set),
                    description: description.map_or(FieldPatch::Keep, FieldPatch::Set),
                    copyright: copyright.map_or(FieldPatch::Keep, FieldPatch::Set),
                    digital_source_type: digital_source
                        .map_or(FieldPatch::Keep, |s| FieldPatch::Set(DigitalSourceType::from_iptc_uri(&s))),
                    ai_generator: ai_generator.map_or(FieldPatch::Keep, FieldPatch::Set),
                    ai_model: ai_model.map_or(FieldPatch::Keep, FieldPatch::Set),
                    ai_prompt: ai_prompt.map_or(FieldPatch::Keep, FieldPatch::Set),
                    chapters: chapters_patch,
                    custom_tags: if parsed_custom.is_empty() {
                        FieldPatch::Keep
                    } else {
                        FieldPatch::Set(parsed_custom)
                    },
                };
                let res = wandel_core::write_video_meta_batch(&inputs, &patch, ff, fp);
                println!(
                    "Updated video metadata on {} file(s) ({} failed)",
                    res.updated,
                    res.failed.len()
                );
                for (p, err) in &res.failed {
                    eprintln!("  Failed {}: {}", p, err);
                }
                if !res.failed.is_empty() {
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoMetaExport { inputs, output } => {
            let Some(ref fp) = ffprobe else {
                eprintln!("ffprobe not found on PATH.");
                std::process::exit(1);
            };
            match wandel_core::export_video_meta_csv(&inputs, &output, fp) {
                Ok((count, bytes)) => println!(
                    "Exported {} video metadata row(s) -> {} ({:.1} KB)",
                    count,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Video metadata CSV export failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoMetaImport { csv } => {
            let (Some(ref ff), Some(ref fp)) = (ffmpeg, ffprobe) else {
                eprintln!("FFmpeg & ffprobe are required for video-meta-import.");
                std::process::exit(1);
            };
            match wandel_core::import_video_meta_csv(&csv, ff, fp) {
                Ok(res) => {
                    println!(
                        "Imported CSV metadata into {} video(s) ({} failed)",
                        res.updated,
                        res.failed.len()
                    );
                    if !res.failed.is_empty() {
                        std::process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("Video metadata CSV import failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfBookmarks { input, json } => {
            match wandel_core::extract_pdf_bookmarks(&input) {
                Ok(bms) if json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&bms).unwrap_or_else(|_| "[]".into())
                    );
                }
                Ok(bms) if bms.is_empty() => {
                    println!("No bookmarks found in {}", input.display());
                }
                Ok(bms) => {
                    for bm in &bms {
                        let indent = "  ".repeat(bm.level as usize);
                        println!("{}[Page {}] {}", indent, bm.page, bm.title);
                    }
                }
                Err(e) => {
                    eprintln!("PDF bookmarks extraction failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfSetBookmarks {
            input,
            output,
            bookmarks,
        } => {
            let mut parsed = Vec::new();
            for spec in &bookmarks {
                if let Some((pg_str, title)) = spec.split_once(':') {
                    if let Ok(page) = pg_str.trim().parse::<usize>() {
                        parsed.push(wandel_core::PdfBookmark {
                            level: 0,
                            title: title.trim().to_string(),
                            page,
                        });
                        continue;
                    }
                }
                eprintln!("Invalid --bookmark '{}'. Expected 'page:Title' (e.g. '1:Intro').", spec);
                std::process::exit(1);
            }
            match wandel_core::set_pdf_bookmarks(&input, &output, &parsed) {
                Ok((cnt, bytes)) => println!(
                    "Wrote {} PDF bookmark(s) -> {} ({:.1} KB)",
                    cnt,
                    output.display(),
                    bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF set bookmarks failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoFramePreview {
            input,
            output,
            at,
            video_filter,
            brightness,
            contrast,
            saturation,
            noir,
            cinema_bars,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            let mut vs = VideoSettings {
                brightness: brightness.clamp(-1.0, 1.0),
                contrast: contrast.clamp(0.2, 2.0),
                saturation: saturation.clamp(0.0, 3.0),
                video_noir: noir,
                cinema_bars,
                ..Default::default()
            };
            if let Some(vf) = video_filter.as_deref() {
                vs.color_filter = match vf.to_ascii_lowercase().as_str() {
                    "cinematic" => wandel_core::VideoColorFilter::Cinematic,
                    "vintage" => wandel_core::VideoColorFilter::Vintage,
                    "vivid" => wandel_core::VideoColorFilter::Vivid,
                    "warm" => wandel_core::VideoColorFilter::Warm,
                    "cool" => wandel_core::VideoColorFilter::Cool,
                    "bw_tonal" | "bw" => wandel_core::VideoColorFilter::BwTonal,
                    "super8" => wandel_core::VideoColorFilter::Super8,
                    _ => wandel_core::VideoColorFilter::None,
                };
            }
            match wandel_core::preview_video_frame_fx(&input, at, &vs, ff) {
                Ok(png_bytes) => {
                    if let Some(parent) = output.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Err(e) = std::fs::write(&output, &png_bytes) {
                        eprintln!("Failed to save preview PNG: {}", e);
                        std::process::exit(1);
                    }
                    println!(
                        "Rendered FX preview frame ({:.2}s) -> {} ({:.1} KB)",
                        at,
                        output.display(),
                        png_bytes.len() as f64 / 1024.0
                    );
                }
                Err(e) => {
                    eprintln!("Video frame preview failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::VideoTransitions { json } => {
            let list = wandel_core::list_video_transitions();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".into())
                );
            } else {
                println!("Top 10 World-Class Transitions:");
                for t in list.iter().filter(|t| t.top10) {
                    println!("  * {:<14} [{}] {}", t.id, t.category, t.label);
                }
                println!("\nAll {} Transitions:", list.len());
                for t in &list {
                    println!("  - {:<14} [{}] {}", t.id, t.category, t.label);
                }
            }
        }
        Commands::VideoEdit { project, output } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            let raw = match std::fs::read_to_string(&project) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to read project JSON: {}", e);
                    std::process::exit(1);
                }
            };
            let proj: wandel_core::TimelineProject = match serde_json::from_str(&raw) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Invalid TimelineProject JSON: {}", e);
                    std::process::exit(1);
                }
            };
            let hw = probe_hardware(Some(ff), ffprobe.as_deref());
            let cancel = Arc::new(AtomicBool::new(false));
            match wandel_core::render_timeline_project(
                &proj,
                &output,
                &hw,
                ff,
                ffprobe.as_deref(),
                &cancel,
                |_, _| {},
            ) {
                Ok(res) => println!(
                    "Rendered timeline ({:.1}s, encoder={}) -> {} ({:.1} KB)",
                    res.duration_secs,
                    res.encoder_used,
                    res.output_path,
                    res.output_bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("Timeline render failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Tts {
            text,
            file,
            output,
            engine,
            voice,
            speed,
            pitch,
            normalize,
            srt,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            let script = if let Some(t) = text {
                t
            } else if let Some(fp) = file {
                match std::fs::read_to_string(&fp) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Failed to read script file: {}", e);
                        std::process::exit(1);
                    }
                }
            } else {
                eprintln!("Provide either --text \"...\" or --file <path>.");
                std::process::exit(1);
            };
            let eng = match engine.to_lowercase().as_str() {
                "system" => wandel_core::TtsEngineKind::System,
                "piper" => wandel_core::TtsEngineKind::Piper,
                "kokoro" => wandel_core::TtsEngineKind::Kokoro,
                _ => wandel_core::TtsEngineKind::Auto,
            };
            let fmt = match output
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
                text: script,
                engine: eng,
                voice_id: voice,
                speed,
                pitch_semitones: pitch,
                format: fmt,
                normalize_lufs: normalize,
                generate_srt: srt,
                branding: wandel_core::MediaBrandingSettings::default(),
            };
            match wandel_core::synthesize_tts(&opts, &output, ff, ffprobe.as_deref()) {
                Ok(res) => println!(
                    "Synthesized {:.1}s speech (engine={}, voice={}) -> {} ({:.1} KB){}",
                    res.duration_secs,
                    res.engine_used,
                    res.voice_used,
                    res.output_path,
                    res.output_bytes as f64 / 1024.0,
                    res.srt_path
                        .as_deref()
                        .map(|p| format!(" + SRT {}", p))
                        .unwrap_or_default()
                ),
                Err(e) => {
                    eprintln!("TTS synthesis failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::TtsVoices { json } => {
            let voices = wandel_core::list_all_tts_voices();
            if json {
                println!("{}", serde_json::to_string_pretty(&voices).unwrap_or_default());
            } else {
                for v in voices {
                    println!(
                        "{:<24} {:<10} [{:?}] {} ({})",
                        v.id,
                        v.language,
                        v.engine,
                        if v.installed { "ready" } else { "download" },
                        v.quality
                    );
                }
            }
        }
        Commands::Transcribe {
            input,
            output,
            model,
            language,
            translate,
            start,
            end,
            max_chars,
            timestamps,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            let opts = wandel_core::TranscribeOptions {
                model_id: model,
                language,
                translate_to_english: translate,
                start_secs: start,
                end_secs: end,
                max_chars,
            };
            let cancel = AtomicBool::new(false);
            let result = wandel_core::transcribe_media(&input, &opts, ff, &cancel, |p| {
                eprint!("\r[{}] {:5.1}%   ", p.stage, p.percent);
            });
            eprintln!();
            let saved = result.and_then(|res| {
                if res.cues.is_empty() {
                    return Err(wandel_core::WandelError::InvalidSettings(
                        "No speech was found in this file.".into(),
                    ));
                }
                wandel_core::save_transcript_file(&res.cues, &output, timestamps)?;
                Ok(res)
            });
            match saved {
                Ok(res) => println!(
                    "Transcribed {:.1}s into {} cue(s) with {} -> {}",
                    res.duration_secs,
                    res.cues.len(),
                    res.model_used,
                    output.display()
                ),
                Err(e) => {
                    eprintln!("Transcription failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::AiModels {
            action,
            model_id,
            category,
            refresh,
            base_url,
            json,
        } => {
            let cat = category.as_deref().and_then(|c| match c.to_lowercase().as_str() {
                "tts" => Some(wandel_core::AiModelCategory::Tts),
                "llm" => Some(wandel_core::AiModelCategory::Llm),
                "stt" => Some(wandel_core::AiModelCategory::Stt),
                _ => None,
            });
            match action.to_lowercase().as_str() {
                "list" => {
                    let models =
                        wandel_core::list_ai_models_with_base(cat, refresh, base_url.as_deref());
                    if json {
                        println!("{}", serde_json::to_string_pretty(&models).unwrap_or_default());
                    } else {
                        for m in models {
                            let state = if m.installed {
                                "installed".to_string()
                            } else if m.partial_bytes > 0 {
                                format!("partial ({:.1} MB)", m.partial_bytes as f64 / 1_048_576.0)
                            } else {
                                "available".to_string()
                            };
                            println!(
                                "{:<30} [{:?}] {:>7.1} MB  {:<18} {}",
                                m.spec.id,
                                m.spec.category,
                                m.spec.total_size_bytes as f64 / 1_048_576.0,
                                state,
                                m.spec.name
                            );
                        }
                    }
                }
                "download" => {
                    let Some(id) = model_id else {
                        eprintln!("Specify a model_id to download.");
                        std::process::exit(1);
                    };
                    let cancel = Arc::new(AtomicBool::new(false));
                    match wandel_core::download_ai_model_with_base(
                        &id,
                        base_url.as_deref(),
                        &cancel,
                        |p| {
                        let mb_done = p.downloaded_bytes as f64 / 1_048_576.0;
                        let mb_tot = p.total_bytes as f64 / 1_048_576.0;
                        let mb_s = p.speed_bytes_per_sec / 1_048_576.0;
                        let eta_s = p
                            .eta_secs
                            .map(|s| format!(" ETA {:.0}s", s))
                            .unwrap_or_default();
                        eprint!(
                            "\r[{}] {:5.1}% ({:.1}/{:.1} MB @ {:.1} MB/s{}) [{}]   ",
                            p.stage, p.percent, mb_done, mb_tot, mb_s, eta_s, p.active_mirror
                        );
                    }) {
                        Ok(st) => {
                            eprintln!();
                            println!(
                                "Downloaded {} -> {}",
                                st.spec.name,
                                st.local_path.unwrap_or_default()
                            );
                        }
                        Err(e) => {
                            eprintln!("\nDownload failed: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
                "delete" => {
                    let Some(id) = model_id else {
                        eprintln!("Specify a model_id to delete.");
                        std::process::exit(1);
                    };
                    match wandel_core::delete_ai_model(&id) {
                        Ok(freed) => println!(
                            "Deleted {} (freed {:.1} MB)",
                            id,
                            freed as f64 / 1_048_576.0
                        ),
                        Err(e) => {
                            eprintln!("Delete failed: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
                other => {
                    eprintln!("Unknown ai-models action '{}'. Use list, download, or delete.", other);
                    std::process::exit(1);
                }
            }
        }
        Commands::PdfAudiobook {
            input,
            output,
            engine,
            voice,
            speed,
            srt,
        } => {
            let Some(ref ff) = ffmpeg else {
                eprintln!("FFmpeg not found on PATH.");
                std::process::exit(1);
            };
            let eng = match engine.to_lowercase().as_str() {
                "system" => wandel_core::TtsEngineKind::System,
                "piper" => wandel_core::TtsEngineKind::Piper,
                "kokoro" => wandel_core::TtsEngineKind::Kokoro,
                _ => wandel_core::TtsEngineKind::Auto,
            };
            let fmt = match output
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
                text: String::new(),
                engine: eng,
                voice_id: voice,
                speed,
                pitch_semitones: 0.0,
                format: fmt,
                normalize_lufs: true,
                generate_srt: srt,
                branding: wandel_core::MediaBrandingSettings::default(),
            };
            match wandel_core::pdf_to_audiobook(&input, opts, &output, ff, ffprobe.as_deref()) {
                Ok(res) => println!(
                    "Created audiobook ({:.1}s, voice={}) -> {} ({:.1} KB)",
                    res.duration_secs,
                    res.voice_used,
                    res.output_path,
                    res.output_bytes as f64 / 1024.0
                ),
                Err(e) => {
                    eprintln!("PDF audiobook failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Mcp {
            allowed_dirs,
            http,
            token,
        } => {
            let server = std::sync::Arc::new(wandel_mcp::McpServer::with_allowed_dirs(
                ffmpeg,
                ffprobe,
                allowed_dirs,
            ));
            let res = if let Some(addr) = http {
                wandel_mcp::serve_http(server, &addr, token)
            } else {
                server.run_stdio()
            };
            if let Err(e) = res {
                eprintln!("Wandel MCP server error: {}", e);
                std::process::exit(1);
            }
        }
        Commands::Pipeline { recipe } => {
            let raw = match std::fs::read_to_string(&recipe) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to read pipeline recipe {}: {}", recipe.display(), e);
                    std::process::exit(1);
                }
            };
            let json_val: serde_json::Value = match serde_json::from_str(&raw) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("Invalid JSON in {}: {}", recipe.display(), e);
                    std::process::exit(1);
                }
            };
            let server = wandel_mcp::McpServer::new(ffmpeg, ffprobe);
            let (payload, is_err) = server.run_pipeline_recipe(&json_val);
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string())
            );
            if is_err {
                std::process::exit(1);
            }
        }
        Commands::Convert {
            inputs,
            to,
            preset,
            quality,
            lossless,
            max_width,
            max_height,
            percent,
            output,
            suffix,
            overwrite,
            keep_metadata,
            no_hw,
            threads,
            target_kb,
            target_mb,
            rotate,
            flip_h,
            flip_v,
            crop,
            mute,
            fps,
            trim_start,
            trim_end,
            trash_originals,
            auto_trim,
            trim_tolerance,
            video_reframe,
            filter,
            remux,
            denoise_audio,
            normalize_audio,
            trim_silence,
            deinterlace,
            video_sharpen,
            gain_db,
            speed,
            auto_levels,
            blur_regions,
            remove_bg,
            remove_bg_tolerance,
            also,
            caption,
            duotone,
            grayscale,
            sharpen,
            blur,
            pixelate,
            vignette,
            brightness,
            contrast,
            saturation,
            corner_radius,
            bg_hex,
            pdf_dpi,
            pdf_pages,
            audio_bitrate,
            sample_rate,
            mono,
            subtitle,
            subtitle_pos,
            subtitle_style,
            subtitle_size,
            subtitle_offset,
            subtitle_soft,
            fade_in,
            fade_out,
            naming_template,
            watermark,
            text_watermark,
            watermark_pos,
            watermark_x,
            watermark_y,
            watermark_size,
            watermark_opacity,
            watermark_margin,
            watermark_color,
            tiled_watermark,
            frame_style,
            filter_strength,
            lut,
            video_filter,
            temperature,
            tint,
            stabilize,
            reframe_crop,
            exposure,
            shadows,
            highlights,
            video_fade,
            auto_crop_black,
            clarity,
            grain,
            pitch,
            video_vignette,
            hue,
            split_tone,
            audio_eq,
            watermark_start,
            watermark_end,
            halation,
            chromatic_aberration,
            video_brightness,
            video_contrast,
            video_saturation,
            dehaze,
            border_px,
            border_hex,
            compress_audio,
            video_grayscale,
            video_blur,
            straighten,
            tilt_shift,
            loop_count,
            video_grain,
            audio_highpass,
            color_splash,
            color_splash_tolerance,
            posterize,
            video_denoise,
            cinema_bars,
            stereo_widen,
            orton_glow,
            sketch,
            video_gamma,
            deflicker,
            audio_limiter,
            crop_box,
            video_crop,
            halftone,
            radial_blur,
            video_temp,
            video_pixelate,
            audio_reverb,
            solarize,
            emboss,
            oil_paint,
            thermal,
            mix_audio_vol,
            dither,
            cyanotype,
            video_hue,
            video_motion_blur,
            audio_chorus,
            anaglyph,
            neon_edges,
            video_rgb_shift,
            video_noir,
            audio_muffle,
            subtitle_karaoke,
            subtitle_accent,
            progress_bar,
            kaleidoscope,
            stencil,
            scanlines,
            channel_swap,
            auto_wb,
            light_leak,
            qr_overlay,
            qr_overlay_pos,
            qr_overlay_size,
            qr_overlay_label,
            lens_distortion,
            reflection,
            audio_wave,
            pad_blur,
            lower_third,
            lower_third_sub,
            lower_third_accent,
            lower_third_start,
            lower_third_dur,
            bloom,
            perspective_tilt,
            mist,
            detail_enhance,
            audio_gate,
            video_negate,
            video_edges,
            replace_bg,
        } => {
            let mut settings = match preset.as_deref() {
                Some("web" | "web_optimized") => Preset::WebOptimized.to_settings(),
                Some("high" | "high_quality") => Preset::HighQuality.to_settings(),
                Some("small" | "small_size") => Preset::SmallSize.to_settings(),
                Some(other) => {
                    eprintln!("Unknown preset '{}'. Use: web, high, or small.", other);
                    std::process::exit(1);
                }
                None => ConversionSettings::default(),
            };

            if let Some(target) = to {
                if let Err(err) = apply_target_format(&mut settings, &target) {
                    eprintln!("Error: {}", err);
                    std::process::exit(1);
                }
            }

            if let Some(q) = quality {
                settings.image.quality = q.clamp(1, 100);
                settings.video.quality = q.clamp(1, 100);
            }
            if lossless {
                settings.image.lossless = true;
            }
            if let Some(pct) = percent {
                let mode = ResizeMode::Percentage { percent: pct };
                settings.image.resize = mode.clone();
                settings.video.resize = mode;
            } else if max_width.is_some() || max_height.is_some() {
                let mode = ResizeMode::MaxDimensions {
                    width: max_width,
                    height: max_height,
                };
                settings.image.resize = mode.clone();
                settings.video.resize = mode;
            }

            settings.image.strip_metadata = !keep_metadata;
            settings.image.target_size_kb = target_kb;
            settings.image.rotate = rotate;
            settings.image.flip_horizontal = flip_h;
            settings.image.flip_vertical = flip_v;
            settings.image.auto_trim_border = auto_trim;
            settings.image.auto_trim_tolerance = trim_tolerance.min(64);
            settings.image.auto_levels = auto_levels;
            settings.image.remove_bg_color = remove_bg;
            settings.image.remove_bg_tolerance = remove_bg_tolerance;
            settings.image.replace_bg_image = replace_bg;
            settings.image.filter_intensity = filter_strength.clamp(0.0, 1.0);
            settings.image.lut_path = lut.clone();
            settings.video.lut_path = lut;
            if let Some(vf) = video_filter.as_deref() {
                settings.video.color_filter = match vf.to_ascii_lowercase().as_str() {
                    "none" => wandel_core::VideoColorFilter::None,
                    "cinematic" => wandel_core::VideoColorFilter::Cinematic,
                    "vintage" => wandel_core::VideoColorFilter::Vintage,
                    "vivid" => wandel_core::VideoColorFilter::Vivid,
                    "warm" => wandel_core::VideoColorFilter::Warm,
                    "cool" => wandel_core::VideoColorFilter::Cool,
                    "bw_tonal" | "bw" => wandel_core::VideoColorFilter::BwTonal,
                    "super8" => wandel_core::VideoColorFilter::Super8,
                    other => {
                        eprintln!(
                            "Unknown --video-filter '{}'. Use: cinematic, vintage, vivid, warm, cool, bw_tonal, or super8.",
                            other
                        );
                        std::process::exit(1);
                    }
                };
            }
            settings.image.caption_text = caption.clone();
            settings.video.caption_text = caption;
            settings.image.halation_strength = halation.clamp(0.0, 1.0);
            settings.image.chromatic_aberration_px = chromatic_aberration.min(12);
            settings.video.brightness = video_brightness.clamp(-1.0, 1.0);
            settings.video.contrast = video_contrast.clamp(0.2, 2.0);
            settings.video.saturation = video_saturation.clamp(0.0, 3.0);
            settings.image.dehaze = dehaze.clamp(0.0, 100.0);
            settings.image.border_px = border_px.min(400);
            settings.image.border_hex = border_hex;
            settings.video.audio_compress = compress_audio;
            settings.video.video_grayscale = video_grayscale;
            settings.video.video_blur = video_blur.clamp(0.0, 20.0);
            settings.image.fine_rotate_deg = straighten.clamp(-45.0, 45.0);
            settings.image.tilt_shift = tilt_shift.clamp(0.0, 1.0);
            settings.video.loop_count = loop_count.clamp(1, 10);
            settings.video.video_grain = video_grain.clamp(0.0, 1.0);
            settings.video.audio_highpass = audio_highpass;
            settings.image.color_splash_hue = color_splash.map(|h| h.rem_euclid(360.0));
            settings.image.color_splash_tolerance = color_splash_tolerance.clamp(5.0, 90.0);
            settings.image.posterize_levels = posterize.min(16);
            settings.video.video_denoise = video_denoise;
            settings.video.cinema_bars = cinema_bars;
            settings.video.audio_stereo_widen = stereo_widen;
            settings.image.orton_glow = orton_glow.clamp(0.0, 1.0);
            settings.image.sketch_strength = sketch.clamp(0.0, 1.0);
            settings.video.video_gamma = video_gamma.clamp(0.2, 3.0);
            settings.video.video_deflicker = deflicker;
            settings.video.audio_limiter = audio_limiter;
            settings.image.halftone_dot_px = halftone.min(24);
            settings.image.radial_blur = radial_blur.clamp(0.0, 1.0);
            settings.video.video_temperature = video_temp.clamp(-1.0, 1.0);
            settings.video.video_pixelate = video_pixelate.min(48);
            settings.video.audio_reverb = audio_reverb;
            settings.image.solarize_threshold = solarize;
            settings.image.emboss_strength = emboss.clamp(0.0, 1.0);
            settings.image.oil_paint_radius = oil_paint.clamp(0, 6);
            settings.image.thermal_strength = thermal.clamp(0.0, 1.0);
            settings.image.dither_levels = if dither >= 2 { dither.clamp(2, 16) } else { 0 };
            settings.image.cyanotype_strength = cyanotype.clamp(0.0, 1.0);
            settings.image.anaglyph_px = if anaglyph >= 2 {
                anaglyph.clamp(2, 24)
            } else {
                0
            };
            settings.image.neon_edges = neon_edges.clamp(0.0, 1.0);
            settings.image.kaleidoscope = kaleidoscope;
            settings.image.stencil_threshold = if stencil >= 32 {
                stencil.clamp(32, 224)
            } else {
                0
            };
            settings.image.scanlines = scanlines.clamp(0.0, 1.0);
            settings.image.auto_white_balance = auto_wb;
            settings.image.light_leak = light_leak.clamp(0.0, 1.0);
            if let Some(qr_text) = qr_overlay.filter(|s| !s.trim().is_empty()) {
                let qpos = match qr_overlay_pos.to_ascii_lowercase().as_str() {
                    "top_left" => wandel_core::WatermarkPosition::TopLeft,
                    "top_center" => wandel_core::WatermarkPosition::TopCenter,
                    "top_right" => wandel_core::WatermarkPosition::TopRight,
                    "middle_left" => wandel_core::WatermarkPosition::MiddleLeft,
                    "center" => wandel_core::WatermarkPosition::Center,
                    "middle_right" => wandel_core::WatermarkPosition::MiddleRight,
                    "bottom_left" => wandel_core::WatermarkPosition::BottomLeft,
                    "bottom_center" => wandel_core::WatermarkPosition::BottomCenter,
                    _ => wandel_core::WatermarkPosition::BottomRight,
                };
                let qro = wandel_core::QrOverlaySettings {
                    content: qr_text,
                    position: qpos,
                    scale_percent: qr_overlay_size.clamp(6.0, 45.0),
                    margin_px: 24,
                    dark_hex: "#111827".into(),
                    light_hex: "#ffffff".into(),
                    frame_label: qr_overlay_label,
                };
                settings.image.qr_overlay = Some(qro.clone());
                settings.video.qr_overlay = Some(qro);
            }
            settings.image.lens_distortion = lens_distortion.clamp(-1.0, 1.0);
            settings.image.reflection_percent = reflection.min(50);
            settings.image.bloom_strength = bloom.clamp(0.0, 1.0);
            settings.image.perspective_tilt = perspective_tilt.clamp(-1.0, 1.0);
            settings.image.mist_strength = mist.clamp(0.0, 1.0);
            settings.image.detail_enhance = detail_enhance.clamp(0.0, 1.0);
            settings.image.pad_blur = pad_blur;
            settings.video.audio_wave_hex = audio_wave.filter(|s| !s.trim().is_empty());
            if let Some(lt_title) = lower_third.filter(|s| !s.trim().is_empty()) {
                settings.video.lower_third = Some(wandel_core::LowerThirdSettings {
                    title: lt_title,
                    subtitle: lower_third_sub.filter(|s| !s.trim().is_empty()),
                    accent_hex: lower_third_accent,
                    start_secs: lower_third_start.max(0.0),
                    duration_secs: lower_third_dur.clamp(0.5, 120.0),
                });
            }
            if let Some(cs) = channel_swap {
                settings.image.channel_swap = match cs.to_ascii_lowercase().as_str() {
                    "rbg" => wandel_core::ChannelSwapMode::Rbg,
                    "grb" => wandel_core::ChannelSwapMode::Grb,
                    "bgr" => wandel_core::ChannelSwapMode::Bgr,
                    "infrared" | "ir" | "aerochrome" => wandel_core::ChannelSwapMode::Infrared,
                    _ => wandel_core::ChannelSwapMode::None,
                };
            }
            settings.video.mix_audio_volume = mix_audio_vol.map(|v| v.clamp(0.05, 1.0));
            settings.video.video_hue_deg = video_hue.clamp(-180.0, 180.0);
            settings.video.video_motion_blur = video_motion_blur;
            settings.video.audio_chorus = audio_chorus;
            settings.video.video_rgb_shift = video_rgb_shift.clamp(0, 16);
            settings.video.video_noir = video_noir;
            settings.video.audio_muffle = audio_muffle;
            settings.video.subtitle_karaoke = subtitle_karaoke;
            settings.video.subtitle_accent_hex = subtitle_accent;
            settings.video.progress_bar_hex = progress_bar;
            settings.video.audio_gate = audio_gate;
            settings.video.video_negate = video_negate;
            settings.video.video_edge_detect = video_edges;
            let parse_norm_crop = |spec: &str| -> Option<wandel_core::NormalizedCrop> {
                let p: Vec<f32> = spec
                    .split(',')
                    .filter_map(|s| s.trim().parse::<f32>().ok())
                    .collect();
                if p.len() == 4 {
                    Some(wandel_core::NormalizedCrop {
                        x: p[0].clamp(0.0, 0.95),
                        y: p[1].clamp(0.0, 0.95),
                        width: p[2].clamp(0.05, 1.0),
                        height: p[3].clamp(0.05, 1.0),
                    })
                } else {
                    None
                }
            };
            if let Some(ref c) = crop_box {
                if let Some(nc) = parse_norm_crop(c) {
                    settings.image.custom_crop = Some(nc);
                    if video_crop.is_none() {
                        settings.video.custom_crop = Some(nc);
                    }
                } else {
                    eprintln!(
                        "Invalid --crop-box '{}'. Expected 'x,y,width,height' in 0..1.",
                        c
                    );
                    std::process::exit(1);
                }
            }
            if let Some(ref vc) = video_crop {
                if let Some(nc) = parse_norm_crop(vc) {
                    settings.video.custom_crop = Some(nc);
                } else {
                    eprintln!(
                        "Invalid --video-crop '{}'. Expected 'x,y,width,height' in 0..1.",
                        vc
                    );
                    std::process::exit(1);
                }
            }
            settings.image.grayscale = grayscale;
            settings.image.sharpen = sharpen;
            settings.image.blur_sigma = blur.clamp(0.0, 20.0);
            settings.image.pixelate_block = pixelate.min(32);
            settings.image.vignette_strength = vignette.clamp(0.0, 1.0);
            settings.image.brightness = brightness.clamp(-100, 100);
            settings.image.contrast = contrast.clamp(-100.0, 100.0);
            settings.image.saturation = saturation.clamp(-100.0, 100.0);
            settings.image.temperature = temperature.clamp(-100.0, 100.0);
            settings.image.tint = tint.clamp(-100.0, 100.0);
            settings.image.exposure = exposure.clamp(-2.0, 2.0);
            settings.image.shadows = shadows.clamp(-100.0, 100.0);
            settings.image.highlights = highlights.clamp(-100.0, 100.0);
            settings.image.clarity = clarity.clamp(-100.0, 100.0);
            settings.image.grain_strength = grain.clamp(0.0, 1.0);
            settings.image.hue_shift = hue.clamp(-180.0, 180.0);
            if let Some(st) = split_tone.as_deref() {
                let parts: Vec<&str> = st.split(',').map(str::trim).collect();
                if parts.len() >= 2 {
                    let strength = parts
                        .get(2)
                        .and_then(|s| s.parse::<f32>().ok())
                        .unwrap_or(0.5)
                        .clamp(0.0, 1.0);
                    settings.image.split_tone =
                        Some((parts[0].to_string(), parts[1].to_string(), strength));
                }
            }
            settings.video.flip_vertical = flip_v;
            settings.video.stabilize = stabilize;
            settings.video.reframe_crop = reframe_crop;
            settings.video.video_fade = video_fade;
            settings.video.auto_crop_black = auto_crop_black;
            settings.video.audio_pitch_semitones = pitch.clamp(-12.0, 12.0);
            settings.video.video_vignette = video_vignette;
            if let Some(eq) = audio_eq.as_deref() {
                settings.video.audio_eq = match eq.to_ascii_lowercase().as_str() {
                    "none" => wandel_core::AudioEqPreset::None,
                    "podcast" => wandel_core::AudioEqPreset::Podcast,
                    "bass_boost" | "bass" => wandel_core::AudioEqPreset::BassBoost,
                    "treble_boost" | "treble" => wandel_core::AudioEqPreset::TrebleBoost,
                    "telephone" | "phone" => wandel_core::AudioEqPreset::Telephone,
                    other => {
                        eprintln!(
                            "Unknown --audio-eq '{}'. Use: podcast, bass_boost, treble_boost, or telephone.",
                            other
                        );
                        std::process::exit(1);
                    }
                };
            }
            settings.image.corner_radius_percent = corner_radius.clamp(0.0, 50.0);
            if let Some(bg) = bg_hex {
                settings.image.background_hex = Some(bg);
            }
            settings.pdf.dpi = pdf_dpi.clamp(72, 300);
            settings.pdf.page_range = pdf_pages;
            settings.video.audio_bitrate_kbps = audio_bitrate.clamp(32, 512);
            settings.video.sample_rate_hz = sample_rate;
            settings.video.mono = mono;
            settings.video.subtitle_path = subtitle;
            settings.video.subtitle_position = match subtitle_pos.to_ascii_lowercase().as_str() {
                "bottom" => wandel_core::SubtitlePosition::Bottom,
                "center" | "middle" => wandel_core::SubtitlePosition::Center,
                "top" => wandel_core::SubtitlePosition::Top,
                _ => wandel_core::SubtitlePosition::SocialSafe,
            };
            settings.video.subtitle_style = match subtitle_style.to_ascii_lowercase().as_str() {
                "bold_yellow" | "yellow" => wandel_core::SubtitleStyle::BoldYellow,
                "clean_outline" | "outline" => wandel_core::SubtitleStyle::CleanOutline,
                "minimal" => wandel_core::SubtitleStyle::Minimal,
                _ => wandel_core::SubtitleStyle::ViralPill,
            };
            settings.video.subtitle_size_percent = subtitle_size.clamp(2.0, 10.0);
            settings.video.subtitle_offset_secs = subtitle_offset.clamp(-60.0, 60.0);
            settings.video.subtitle_soft_mux = subtitle_soft;
            settings.video.fade_in_secs = fade_in;
            settings.video.fade_out_secs = fade_out;
            let wm_pos = match watermark_pos.to_ascii_lowercase().as_str() {
                "top_left" => wandel_core::WatermarkPosition::TopLeft,
                "top_center" => wandel_core::WatermarkPosition::TopCenter,
                "top_right" => wandel_core::WatermarkPosition::TopRight,
                "middle_left" => wandel_core::WatermarkPosition::MiddleLeft,
                "center" => wandel_core::WatermarkPosition::Center,
                "middle_right" => wandel_core::WatermarkPosition::MiddleRight,
                "bottom_left" => wandel_core::WatermarkPosition::BottomLeft,
                "bottom_center" => wandel_core::WatermarkPosition::BottomCenter,
                "custom" => wandel_core::WatermarkPosition::Custom,
                _ => wandel_core::WatermarkPosition::BottomRight,
            };
            if let Some(fs) = frame_style {
                settings.image.frame_style = match fs.to_ascii_lowercase().as_str() {
                    "browser_light" => wandel_core::FrameStyle::BrowserLight,
                    "browser_dark" => wandel_core::FrameStyle::BrowserDark,
                    "polaroid" => wandel_core::FrameStyle::Polaroid,
                    "film_strip" | "filmstrip" | "35mm" => wandel_core::FrameStyle::FilmStrip,
                    _ => wandel_core::FrameStyle::Plain,
                };
            }
            if let Some(wm_path) = watermark {
                let wm = wandel_core::WatermarkSettings {
                    image_path: wm_path,
                    opacity: watermark_opacity.clamp(0.1, 1.0),
                    scale_percent: watermark_size.unwrap_or(18.0).clamp(3.0, 80.0),
                    margin_px: watermark_margin,
                    position: wm_pos,
                    custom_x: watermark_x,
                    custom_y: watermark_y,
                };
                settings.image.watermark = Some(wm.clone());
                settings.video.watermark = Some(wm);
            }
            if let Some(twm_text) = text_watermark {
                let twm = wandel_core::TextWatermarkSettings {
                    text: twm_text,
                    font_size_percent: watermark_size.unwrap_or(4.5).clamp(1.5, 20.0),
                    color: watermark_color,
                    opacity: watermark_opacity.clamp(0.1, 1.0),
                    margin_px: watermark_margin,
                    position: wm_pos,
                    tiled: tiled_watermark,
                    custom_x: watermark_x,
                    custom_y: watermark_y,
                };
                settings.image.text_watermark = Some(twm.clone());
                settings.video.text_watermark = Some(twm);
            }
            settings.video.watermark_start_secs = watermark_start;
            settings.video.watermark_end_secs = watermark_end;
            if let Some(duo) = duotone {
                if let Some((dark, light)) = duo.split_once(',') {
                    settings.image.duotone =
                        Some((dark.trim().to_string(), light.trim().to_string()));
                } else {
                    eprintln!("Invalid --duotone '{}'. Expected #dark,#light", duo);
                    std::process::exit(1);
                }
            }
            if let Some(also_str) = also {
                for tok in also_str.split(',') {
                    let clean = tok.trim().to_ascii_lowercase();
                    if let Some(fmt) = ImageFormat::from_extension(&clean) {
                        if fmt.can_encode() && !settings.image.extra_formats.contains(&fmt) {
                            settings.image.extra_formats.push(fmt);
                        }
                    }
                }
            }
            for spec in blur_regions {
                let parts: Vec<f32> = spec
                    .split(',')
                    .filter_map(|s| s.trim().parse::<f32>().ok())
                    .collect();
                if parts.len() == 4 {
                    settings
                        .image
                        .blur_regions
                        .push(wandel_core::NormalizedCrop {
                            x: parts[0],
                            y: parts[1],
                            width: parts[2],
                            height: parts[3],
                        });
                } else {
                    eprintln!(
                        "Invalid --blur-region '{}'. Expected x,y,w,h (0.0..=1.0).",
                        spec
                    );
                    std::process::exit(1);
                }
            }
            if let Some(c) = crop {
                settings.image.crop_aspect = match c.as_str() {
                    "1:1" | "square" => Some(AspectCrop::Square1x1),
                    "16:9" => Some(AspectCrop::Landscape16x9),
                    "9:16" => Some(AspectCrop::Portrait9x16),
                    "4:3" => Some(AspectCrop::Standard4x3),
                    "3:2" => Some(AspectCrop::Photo3x2),
                    other => {
                        eprintln!(
                            "Unknown crop ratio '{}'. Use 1:1, 16:9, 9:16, 4:3, or 3:2.",
                            other
                        );
                        std::process::exit(1);
                    }
                };
            }
            if let Some(rf) = video_reframe {
                settings.video.aspect_reframe = match rf.as_str() {
                    "9:16" => VideoAspectReframe::Portrait9x16,
                    "4:5" => VideoAspectReframe::Portrait4x5,
                    "1:1" | "square" => VideoAspectReframe::Square1x1,
                    "16:9" => VideoAspectReframe::Landscape16x9,
                    other => {
                        eprintln!(
                            "Unknown video reframe '{}'. Use 9:16, 4:5, 1:1, or 16:9.",
                            other
                        );
                        std::process::exit(1);
                    }
                };
            }
            if let Some(flt) = filter {
                settings.image.filter_preset = match ImageFilterPreset::from_name(&flt) {
                    Some(p) => p,
                    None => {
                        eprintln!(
                            "Unknown filter '{}'. Supported: clarendon, juno, valencia, gingham, lark, ludwig, lofi, xpro2, sierra, aden, g6_brew, smooth_retouch, cozy, super8, s5_tonal, manga, time_warp, sepia, warm, cool, vintage, bw, invert.",
                            flt
                        );
                        std::process::exit(1);
                    }
                };
            }
            settings.video.remux_only = remux;
            settings.video.denoise_audio = denoise_audio;
            settings.video.normalize_loudness = normalize_audio;
            settings.video.trim_silence = trim_silence;
            settings.video.deinterlace = deinterlace;
            settings.video.video_sharpen = video_sharpen;
            settings.video.audio_gain_db = gain_db;
            settings.video.speed = speed;
            settings.video.strip_metadata = !keep_metadata;
            settings.video.use_hardware_accel = !no_hw;
            settings.video.target_size_mb = target_mb;
            settings.video.mute_audio = mute;
            settings.video.max_fps = fps;
            settings.video.trim_start_secs = trim_start;
            settings.video.trim_end_secs = trim_end;
            settings.max_cpu_threads = threads;
            settings.output = OutputSettings {
                output_dir: output,
                suffix,
                rename_template: naming_template,
                overwrite,
                trash_originals,
                ..Default::default()
            };

            let inspected = inspect_paths(&inputs, ffmpeg.as_deref(), ffprobe.as_deref());
            if inspected.is_empty() {
                eprintln!("No supported media files found in the given paths.");
                std::process::exit(1);
            }

            println!("Wandeling {} file(s)...", inspected.len());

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

            let hw = probe_hardware(ffmpeg.as_deref(), ffprobe.as_deref());
            let cancel = Arc::new(AtomicBool::new(false));

            run_batch(
                jobs,
                &settings,
                &hw,
                ffmpeg.as_deref(),
                cancel,
                |ev| match ev {
                    ProgressEvent::FileCompleted {
                        output_path,
                        output_bytes,
                        duration_ms,
                        ..
                    } => {
                        println!(
                            "  [OK] {} ({:.1} KB, {:.2}s)",
                            output_path,
                            output_bytes as f64 / 1024.0,
                            duration_ms as f64 / 1000.0
                        );
                    }
                    ProgressEvent::FileFailed { id, error } => {
                        eprintln!("  [ERR] {}: {}", id, error);
                    }
                    ProgressEvent::BatchFinished {
                        completed,
                        failed,
                        cancelled,
                        total_duration_ms,
                    } => {
                        println!(
                            "Done: {} converted, {} failed, {} cancelled in {:.2}s",
                            completed,
                            failed,
                            cancelled,
                            total_duration_ms as f64 / 1000.0
                        );
                        if failed > 0 {
                            std::process::exit(1);
                        }
                    }
                    _ => {}
                },
            );
        }
    }
}
