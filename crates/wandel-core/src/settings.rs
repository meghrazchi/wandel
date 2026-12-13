use crate::formats::{AudioFormat, ImageFormat, VideoFormat, VideoTarget};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ResizeMode {
    #[default]
    Original,
    MaxDimensions {
        width: Option<u32>,
        height: Option<u32>,
    },
    Exact {
        width: u32,
        height: u32,
        keep_aspect_ratio: bool,
    },
    Percentage {
        percent: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectCrop {
    Square1x1,
    Landscape16x9,
    Portrait9x16,
    Standard4x3,
    Photo3x2,
}

impl AspectCrop {
    pub fn ratio(self) -> (u32, u32) {
        match self {
            AspectCrop::Square1x1 => (1, 1),
            AspectCrop::Landscape16x9 => (16, 9),
            AspectCrop::Portrait9x16 => (9, 16),
            AspectCrop::Standard4x3 => (4, 3),
            AspectCrop::Photo3x2 => (3, 2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedCrop {
    /// 0.0..=1.0
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameGradient {
    #[default]
    None,
    Indigo,
    Sunset,
    Ocean,
    Emerald,
    Midnight,
}

/// Subtitle vertical placement preset for burned-in video captions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrModuleStyle {
    #[default]
    Square,
    Rounded,
    Dots,
    Diamond,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrEyeStyle {
    #[default]
    Square,
    Rounded,
    Circle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrErrorCorrection {
    Low,
    #[default]
    Medium,
    Quartile,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrOptions {
    #[serde(default = "default_qr_dark")]
    pub dark_hex: String,
    #[serde(default = "default_qr_light")]
    pub light_hex: String,
    #[serde(default)]
    pub gradient_hex: Option<String>,
    #[serde(default)]
    pub eye_hex: Option<String>,
    #[serde(default)]
    pub transparent_bg: bool,
    #[serde(default)]
    pub module_style: QrModuleStyle,
    #[serde(default)]
    pub eye_style: QrEyeStyle,
    #[serde(default)]
    pub ec_level: QrErrorCorrection,
    #[serde(default = "default_qr_margin")]
    pub margin_modules: u8,
    #[serde(default)]
    pub logo_path: Option<PathBuf>,
    #[serde(default = "default_qr_logo_scale")]
    pub logo_scale_percent: f32,
    #[serde(default)]
    pub frame_label: Option<String>,
}

fn default_qr_dark() -> String {
    "#111827".into()
}
fn default_qr_light() -> String {
    "#ffffff".into()
}
fn default_qr_margin() -> u8 {
    3
}
fn default_qr_logo_scale() -> f32 {
    20.0
}

impl Default for QrOptions {
    fn default() -> Self {
        Self {
            dark_hex: default_qr_dark(),
            light_hex: default_qr_light(),
            gradient_hex: None,
            eye_hex: None,
            transparent_bg: false,
            module_style: QrModuleStyle::Square,
            eye_style: QrEyeStyle::Square,
            ec_level: QrErrorCorrection::Medium,
            margin_modules: default_qr_margin(),
            logo_path: None,
            logo_scale_percent: default_qr_logo_scale(),
            frame_label: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodedQr {
    pub content: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfQrHit {
    pub page: usize,
    pub content: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfDiffPage {
    pub page: usize,
    pub changed_pixels: u64,
    pub total_pixels: u64,
    pub diff_percent: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfDiffResult {
    pub pages: Vec<PdfDiffPage>,
    pub changed_pages: usize,
    pub max_diff_percent: f32,
    pub output_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfLinkHit {
    pub page: usize,
    pub url: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrOverlaySettings {
    pub content: String,
    #[serde(default)]
    pub position: WatermarkPosition,
    #[serde(default = "default_qr_overlay_scale")]
    pub scale_percent: f32,
    #[serde(default = "default_qr_overlay_margin")]
    pub margin_px: u32,
    #[serde(default = "default_qr_dark")]
    pub dark_hex: String,
    #[serde(default = "default_qr_light")]
    pub light_hex: String,
    #[serde(default)]
    pub frame_label: Option<String>,
}

fn default_qr_overlay_scale() -> f32 {
    16.0
}

fn default_qr_overlay_margin() -> u32 {
    24
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelSwapMode {
    #[default]
    None,
    Rbg,
    Grb,
    Bgr,
    Infrared,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitlePosition {
    /// ~70% down from top: sits safely above Instagram Reels & TikTok bottom UI buttons
    #[default]
    SocialSafe,
    /// Standard bottom edge (~88% down) for YouTube / desktop video
    Bottom,
    /// Center of frame (~50%) for punchy short-form hooks
    Center,
    /// Upper safe area (~14% down)
    Top,
}

/// Visual styling preset for pure-Rust burned-in video subtitles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleStyle {
    /// Bold white text inside a rounded dark translucent pill (TikTok / Reels creator look)
    #[default]
    ViralPill,
    /// Bold bright yellow text with heavy dark stroke (classic viral short-form captions)
    BoldYellow,
    /// Crisp white text with thick black outline and drop shadow
    CleanOutline,
    /// Clean minimal cinema white text with subtle shadow
    Minimal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioEqPreset {
    #[default]
    None,
    Podcast,
    BassBoost,
    TrebleBoost,
    Telephone,
}

impl AudioEqPreset {
    pub fn ffmpeg_filter(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Podcast => Some(
                "highpass=f=85,equalizer=f=200:t=q:w=1:g=-2,equalizer=f=3200:t=q:w=1.2:g=3.5,lowpass=f=14000",
            ),
            Self::BassBoost => Some(
                "equalizer=f=90:t=q:w=1:g=6,equalizer=f=200:t=q:w=1.2:g=2.5",
            ),
            Self::TrebleBoost => Some(
                "equalizer=f=6000:t=q:w=1:g=4.5,equalizer=f=12000:t=q:w=1.2:g=3",
            ),
            Self::Telephone => Some("highpass=f=350,lowpass=f=3200"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoColorFilter {
    #[default]
    None,
    Cinematic,
    Vintage,
    Vivid,
    Warm,
    Cool,
    BwTonal,
    Super8,
}

impl VideoColorFilter {
    pub fn ffmpeg_filter(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Cinematic => Some(
                "eq=contrast=1.14:saturation=1.08:brightness=-0.02,colorbalance=rs=-0.04:gs=0.01:bs=0.06:rh=0.06:gh=0.02:bh=-0.05",
            ),
            Self::Vintage => Some(
                "eq=contrast=0.92:saturation=0.78:brightness=0.03,colorbalance=rs=0.05:gs=0.02:bs=-0.05:rm=0.04:gm=0.01:bm=-0.04,vignette=PI/5",
            ),
            Self::Vivid => Some("eq=contrast=1.12:saturation=1.35:brightness=0.02"),
            Self::Warm => Some("eq=saturation=1.08,colorbalance=rs=0.06:gs=0.02:bs=-0.06:rh=0.08:gh=0.03:bh=-0.07"),
            Self::Cool => Some("eq=saturation=1.05,colorbalance=rs=-0.05:gs=0.01:bs=0.08:rh=-0.06:gh=0.01:bh=0.07"),
            Self::BwTonal => Some("hue=s=0,eq=contrast=1.22:brightness=-0.02"),
            Self::Super8 => Some(
                "eq=contrast=1.06:saturation=0.88:brightness=0.02,colorbalance=rs=0.08:gs=0.02:bs=-0.08,noise=alls=8:allf=t+u,vignette=PI/4",
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LowerThirdSettings {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default = "default_lower_third_accent")]
    pub accent_hex: String,
    #[serde(default = "default_lower_third_start")]
    pub start_secs: f32,
    #[serde(default = "default_lower_third_dur")]
    pub duration_secs: f32,
}

fn default_lower_third_accent() -> String {
    "#6366f1".into()
}

fn default_lower_third_start() -> f32 {
    0.5
}

fn default_lower_third_dur() -> f32 {
    5.0
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameStyle {
    #[default]
    Plain,
    BrowserLight,
    BrowserDark,
    Polaroid,
    FilmStrip,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFilterPreset {
    #[default]
    None,
    Sepia,
    Warm,
    Cool,
    Vintage,
    HighContrastBw,
    Invert,
    Clarendon,
    Juno,
    Valencia,
    Gingham,
    Lark,
    Ludwig,
    Lofi,
    Xpro2,
    Sierra,
    Aden,
    G6Brew,
    SmoothRetouch,
    Cozy,
    Super8,
    S5Tonal,
    Manga,
    TimeWarp,
}

impl ImageFilterPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sepia => "sepia",
            Self::Warm => "warm",
            Self::Cool => "cool",
            Self::Vintage => "vintage",
            Self::HighContrastBw => "high_contrast_bw",
            Self::Invert => "invert",
            Self::Clarendon => "clarendon",
            Self::Juno => "juno",
            Self::Valencia => "valencia",
            Self::Gingham => "gingham",
            Self::Lark => "lark",
            Self::Ludwig => "ludwig",
            Self::Lofi => "lofi",
            Self::Xpro2 => "xpro2",
            Self::Sierra => "sierra",
            Self::Aden => "aden",
            Self::G6Brew => "g6_brew",
            Self::SmoothRetouch => "smooth_retouch",
            Self::Cozy => "cozy",
            Self::Super8 => "super8",
            Self::S5Tonal => "s5_tonal",
            Self::Manga => "manga",
            Self::TimeWarp => "time_warp",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Some(Self::None),
            "sepia" => Some(Self::Sepia),
            "warm" => Some(Self::Warm),
            "cool" => Some(Self::Cool),
            "vintage" => Some(Self::Vintage),
            "bw" | "high_contrast_bw" => Some(Self::HighContrastBw),
            "invert" => Some(Self::Invert),
            "clarendon" => Some(Self::Clarendon),
            "juno" => Some(Self::Juno),
            "valencia" => Some(Self::Valencia),
            "gingham" => Some(Self::Gingham),
            "lark" => Some(Self::Lark),
            "ludwig" => Some(Self::Ludwig),
            "lofi" | "lo-fi" => Some(Self::Lofi),
            "xpro2" | "x-pro2" | "x-pro-ii" => Some(Self::Xpro2),
            "sierra" => Some(Self::Sierra),
            "aden" => Some(Self::Aden),
            "g6" | "brew" | "g6_brew" => Some(Self::G6Brew),
            "smooth_retouch" | "retouch" => Some(Self::SmoothRetouch),
            "cozy" => Some(Self::Cozy),
            "super8" | "vintage_film" => Some(Self::Super8),
            "s5_tonal" | "s5" | "tonal" => Some(Self::S5Tonal),
            "manga" | "anime" => Some(Self::Manga),
            "time_warp" | "timewarp" => Some(Self::TimeWarp),
            _ => None,
        }
    }

    pub fn all_presets() -> &'static [Self] {
        &[
            Self::None,
            Self::Clarendon,
            Self::Juno,
            Self::Valencia,
            Self::Gingham,
            Self::Lark,
            Self::Ludwig,
            Self::Lofi,
            Self::Xpro2,
            Self::Sierra,
            Self::Aden,
            Self::G6Brew,
            Self::SmoothRetouch,
            Self::Cozy,
            Self::Super8,
            Self::S5Tonal,
            Self::Manga,
            Self::TimeWarp,
            Self::Sepia,
            Self::Warm,
            Self::Cool,
            Self::Vintage,
            Self::HighContrastBw,
            Self::Invert,
        ]
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoPlaybackMode {
    #[default]
    Normal,
    Reverse,
    Boomerang,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoAspectReframe {
    #[default]
    None,
    Portrait9x16,
    Portrait4x5,
    Square1x1,
    Landscape16x9,
}

impl VideoAspectReframe {
    pub fn target_dimensions(self) -> Option<(u32, u32)> {
        match self {
            VideoAspectReframe::None => None,
            VideoAspectReframe::Portrait9x16 => Some((1080, 1920)),
            VideoAspectReframe::Portrait4x5 => Some((1080, 1350)),
            VideoAspectReframe::Square1x1 => Some((1080, 1080)),
            VideoAspectReframe::Landscape16x9 => Some((1920, 1080)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkPosition {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    #[default]
    BottomRight,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkSettings {
    pub image_path: PathBuf,
    /// 0.1..=1.0
    pub opacity: f32,
    /// Watermark width as percentage of base image width (3..=80)
    pub scale_percent: f32,
    pub margin_px: u32,
    pub position: WatermarkPosition,
    /// Normalized X center anchor (0.0..=1.0) when `position == WatermarkPosition::Custom`
    #[serde(default)]
    pub custom_x: Option<f32>,
    /// Normalized Y center anchor (0.0..=1.0) when `position == WatermarkPosition::Custom`
    #[serde(default)]
    pub custom_y: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfPageFit {
    #[default]
    FitToImage,
    A4,
    Letter,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextWatermarkSettings {
    pub text: String,
    /// Font size as percentage of image width (1.5..=20)
    pub font_size_percent: f32,
    /// Hex color e.g. "#ffffff"
    pub color: String,
    /// 0.1..=1.0
    pub opacity: f32,
    pub margin_px: u32,
    pub position: WatermarkPosition,
    /// Tile watermark diagonally across the entire image canvas
    #[serde(default)]
    pub tiled: bool,
    /// Normalized X center anchor (0.0..=1.0) when `position == WatermarkPosition::Custom`
    #[serde(default)]
    pub custom_x: Option<f32>,
    /// Normalized Y center anchor (0.0..=1.0) when `position == WatermarkPosition::Custom`
    #[serde(default)]
    pub custom_y: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactSheetOptions {
    /// Columns (0 = auto sqrt)
    #[serde(default)]
    pub columns: u32,
    /// Max cell width/height in pixels
    #[serde(default = "default_cell_size")]
    pub cell_size: u32,
    /// Gap between cells in pixels
    #[serde(default = "default_gap")]
    pub gap_px: u32,
    /// Background hex color
    #[serde(default = "default_sheet_bg")]
    pub background_hex: String,
    /// Render filename captions beneath every tile
    #[serde(default)]
    pub show_labels: bool,
}

fn default_cell_size() -> u32 {
    400
}

fn default_gap() -> u32 {
    16
}

fn default_sheet_bg() -> String {
    "#18181b".into()
}

impl Default for ContactSheetOptions {
    fn default() -> Self {
        Self {
            columns: 0,
            cell_size: default_cell_size(),
            gap_px: default_gap(),
            background_hex: default_sheet_bg(),
            show_labels: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSettings {
    /// Rasterization DPI (72, 150, 300)
    #[serde(default = "default_pdf_dpi")]
    pub dpi: u16,
    /// Optional 1-based page range e.g. "1-5,8" (empty = all pages)
    #[serde(default)]
    pub page_range: String,
}

fn default_pdf_dpi() -> u16 {
    150
}

impl Default for PdfSettings {
    fn default() -> Self {
        Self {
            dpi: 150,
            page_range: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSettings {
    pub format: ImageFormat,
    /// 1..=100
    pub quality: u8,
    pub lossless: bool,
    pub resize: ResizeMode,
    pub never_upscale: bool,
    #[serde(default = "default_true")]
    pub strip_metadata: bool,
    /// Optional target max file size in KB (binary searches quality)
    #[serde(default)]
    pub target_size_kb: Option<u32>,
    /// Clockwise rotation in degrees: 0, 90, 180, 270
    #[serde(default)]
    pub rotate: u16,
    #[serde(default)]
    pub flip_horizontal: bool,
    #[serde(default)]
    pub flip_vertical: bool,
    #[serde(default)]
    pub crop_aspect: Option<AspectCrop>,
    /// Optional visual custom crop rectangle (normalized 0.0..=1.0)
    #[serde(default)]
    pub custom_crop: Option<NormalizedCrop>,
    /// Pad image into target aspect ratio without cropping
    #[serde(default)]
    pub pad_aspect: Option<AspectCrop>,
    /// When pad_aspect is set, fill padded bars with a zoom-blurred darkened copy of the image
    #[serde(default)]
    pub pad_blur: bool,
    /// Auto-trim excess transparent or solid-color margins before resizing/framing
    #[serde(default)]
    pub auto_trim_border: bool,
    /// Per-channel tolerance (0..=64) for auto-trim border detection
    #[serde(default = "default_trim_tolerance")]
    pub auto_trim_tolerance: u8,
    /// Rounded corner radius as % of min(width, height) (0..=50)
    #[serde(default)]
    pub corner_radius_percent: f32,
    /// Outer screenshot frame padding in pixels (0..=120)
    #[serde(default)]
    pub frame_padding_px: u32,
    /// Gradient backdrop for screenshot frame
    #[serde(default)]
    pub frame_gradient: FrameGradient,
    /// Mockup frame style (plain, browser_light, browser_dark, polaroid)
    #[serde(default)]
    pub frame_style: FrameStyle,
    /// Soft drop shadow behind image when frame padding > 0
    #[serde(default)]
    pub drop_shadow: bool,
    #[serde(default)]
    pub grayscale: bool,
    #[serde(default)]
    pub sharpen: bool,
    /// Automatic 1%-99% luminance histogram contrast stretch
    #[serde(default)]
    pub auto_levels: bool,
    /// One-click color grading / filter preset
    #[serde(default)]
    pub filter_preset: ImageFilterPreset,
    /// Filter strength / blend intensity (0.0..=1.0, default 1.0)
    #[serde(default = "default_one")]
    pub filter_intensity: f32,
    /// Optional custom Adobe/DaVinci `.cube` 3D LUT file path for color grading
    #[serde(default)]
    pub lut_path: Option<PathBuf>,
    /// Gaussian blur sigma (0.0..=20.0)
    #[serde(default)]
    pub blur_sigma: f32,
    /// Pixelate / mosaic block size in px (0 = off, 2..=32)
    #[serde(default)]
    pub pixelate_block: u32,
    /// Radial vignette strength (0.0..=1.0)
    #[serde(default)]
    pub vignette_strength: f32,
    /// -100..=100
    #[serde(default)]
    pub brightness: i32,
    /// -100.0..=100.0
    #[serde(default)]
    pub contrast: f32,
    /// -100.0..=100.0
    #[serde(default)]
    pub saturation: f32,
    /// White balance color temperature (-100.0 cool blue .. +100.0 warm amber)
    #[serde(default)]
    pub temperature: f32,
    /// White balance tint (-100.0 green .. +100.0 magenta)
    #[serde(default)]
    pub tint: f32,
    /// Exposure compensation in EV stops (-2.0..=2.0)
    #[serde(default)]
    pub exposure: f32,
    /// Shadow tone recovery (-100.0..=100.0, lifts darks without clipping highlights)
    #[serde(default)]
    pub shadows: f32,
    /// Highlight tone recovery (-100.0..=100.0, pulls down brights without crushing shadows)
    #[serde(default)]
    pub highlights: f32,
    /// Midtone local contrast / clarity (-100.0..=100.0)
    #[serde(default)]
    pub clarity: f32,
    /// Analog monochrome film grain strength (0.0..=1.0)
    #[serde(default)]
    pub grain_strength: f32,
    /// Hue rotation in degrees (-180.0..=180.0)
    #[serde(default)]
    pub hue_shift: f32,
    /// Optional split-toning `(shadow_hex, highlight_hex, strength 0.0..=1.0)`
    #[serde(default)]
    pub split_tone: Option<(String, String, f32)>,
    /// 35mm analog film halation / warm highlight bloom strength (0.0..=1.0)
    #[serde(default)]
    pub halation_strength: f32,
    /// Horizontal RGB chromatic aberration lens fringe offset in pixels (0..=12)
    #[serde(default)]
    pub chromatic_aberration_px: u32,
    /// Atmospheric dehaze / black-point haze removal (-100.0..=100.0)
    #[serde(default)]
    pub dehaze: f32,
    /// Optional uniform solid gallery mat border width in pixels (0..=80)
    #[serde(default)]
    pub border_px: u32,
    /// Hex color for solid gallery mat border (default "#ffffff")
    #[serde(default = "default_bg_hex")]
    pub border_hex: Option<String>,
    /// Fine horizon-leveling rotation angle in degrees (-45.0..=45.0) with auto inscribed crop
    #[serde(default)]
    pub fine_rotate_deg: f32,
    /// Tilt-shift miniature focus blur strength (0.0..=1.0)
    #[serde(default)]
    pub tilt_shift: f32,
    /// Optional selective color splash target hue in degrees (0.0..=360.0)
    #[serde(default)]
    pub color_splash_hue: Option<f32>,
    /// Hue tolerance window in degrees (5.0..=90.0, default 28.0) for selective color splash
    #[serde(default = "default_color_splash_tolerance")]
    pub color_splash_tolerance: f32,
    /// Optional posterize bit-depth quantization levels (0 = off, 2..=16)
    #[serde(default)]
    pub posterize_levels: u8,
    /// Orton dreamy photographic glow strength (0.0..=1.0)
    #[serde(default)]
    pub orton_glow: f32,
    /// Charcoal ink edge-detection sketch blend strength (0.0..=1.0)
    #[serde(default)]
    pub sketch_strength: f32,
    /// Print/comic circular halftone dot-screen cell size in pixels (0 = off, 4..=24)
    #[serde(default)]
    pub halftone_dot_px: u32,
    /// Radial center-outward action zoom blur strength (0.0..=1.0)
    #[serde(default)]
    pub radial_blur: f32,
    /// Analog darkroom Sabattier solarize threshold (0 = off, 32..=224)
    #[serde(default)]
    pub solarize_threshold: u8,
    /// Directional 3D relief emboss blend strength (0.0..=1.0)
    #[serde(default)]
    pub emboss_strength: f32,
    /// Artistic painterly oil-paint brush radius in pixels (0 = off, 1..=6)
    #[serde(default)]
    pub oil_paint_radius: u32,
    /// False-color Ironbow/Inferno thermal heatmap blend strength (0.0..=1.0)
    #[serde(default)]
    pub thermal_strength: f32,
    /// Floyd-Steinberg retro error-diffusion dithering levels per channel (0 = off, 2..=16)
    #[serde(default)]
    pub dither_levels: u8,
    /// Prussian-blue photographic cyanotype blueprint toning strength (0.0..=1.0)
    #[serde(default)]
    pub cyanotype_strength: f32,
    /// Horizontal red/cyan 3D anaglyph stereoscopic pixel shift (0 = off, 2..=24)
    #[serde(default)]
    pub anaglyph_px: u32,
    /// Electric cyan/magenta Sobel neon edge glow blend strength (0.0..=1.0)
    #[serde(default)]
    pub neon_edges: f32,
    /// 4-way symmetrical kaleidoscope mirror of the top-left quadrant
    #[serde(default)]
    pub kaleidoscope: bool,
    /// 1-bit high-contrast graphic stencil cutout threshold (0 = off, 32..=224)
    #[serde(default)]
    pub stencil_threshold: u8,
    /// Retro CRT horizontal scanlines blend strength (0.0..=1.0)
    #[serde(default)]
    pub scanlines: f32,
    /// RGB channel permutation or false-color Infrared Aerochrome look
    #[serde(default)]
    pub channel_swap: ChannelSwapMode,
    /// Gray-World automatic white-balance color-cast neutralizer
    #[serde(default)]
    pub auto_white_balance: bool,
    /// 35mm analog film-edge warm light leak screen-blend strength (0.0..=1.0)
    #[serde(default)]
    pub light_leak: f32,
    /// Optional branded corner QR code overlay stamped onto the image
    #[serde(default)]
    pub qr_overlay: Option<QrOverlaySettings>,
    /// Radial lens barrel/pincushion distortion (-1.0 de-fish to +1.0 fisheye)
    #[serde(default)]
    pub lens_distortion: f32,
    /// Glossy floor mirror reflection height as percent of image height (0..=50)
    #[serde(default)]
    pub reflection_percent: u8,
    /// Cinematic highlight bloom glow blend strength (0.0..=1.0)
    #[serde(default)]
    pub bloom_strength: f32,
    /// Horizontal 3D perspective trapezoid tilt (-1.0 left to +1.0 right)
    #[serde(default)]
    pub perspective_tilt: f32,
    /// Cinema Black Pro-Mist highlight diffusion & soft shadow lift (0.0..=1.0)
    #[serde(default)]
    pub mist_strength: f32,
    /// Adaptive local contrast / micro-detail enhancement (0.0..=1.0)
    #[serde(default)]
    pub detail_enhance: f32,
    /// Fill color for transparent pixels when encoding to JPG/BMP (default "#ffffff")
    #[serde(default = "default_bg_hex")]
    pub background_hex: Option<String>,
    #[serde(default)]
    pub watermark: Option<WatermarkSettings>,
    #[serde(default)]
    pub text_watermark: Option<TextWatermarkSettings>,
    /// Optional privacy redaction blur rectangles (normalized 0.0..=1.0)
    #[serde(default)]
    pub blur_regions: Vec<NormalizedCrop>,
    /// Optional solid background removal key color ("auto" samples 4 corners, or "#RRGGBB")
    #[serde(default)]
    pub remove_bg_color: Option<String>,
    /// Per-channel RGB distance tolerance (0..=120) for solid background removal
    #[serde(default = "default_remove_bg_tolerance")]
    pub remove_bg_tolerance: u8,
    /// Optional background photo path to composite behind the subject (Green Screen / BG Replace)
    #[serde(default)]
    pub replace_bg_image: Option<PathBuf>,
    /// Optional additional image formats to encode simultaneously from a single decode
    #[serde(default)]
    pub extra_formats: Vec<ImageFormat>,
    /// Optional bottom caption bar text rendered cleanly below the image
    #[serde(default)]
    pub caption_text: Option<String>,
    /// Optional duotone color grading pair `(shadow_hex, highlight_hex)`
    #[serde(default)]
    pub duotone: Option<(String, String)>,
}

fn default_remove_bg_tolerance() -> u8 {
    24
}

fn default_color_splash_tolerance() -> f32 {
    28.0
}

fn default_one() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_bg_hex() -> Option<String> {
    Some("#ffffff".into())
}

fn default_trim_tolerance() -> u8 {
    12
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            format: ImageFormat::Webp,
            quality: 82,
            lossless: false,
            resize: ResizeMode::Original,
            never_upscale: true,
            strip_metadata: true,
            target_size_kb: None,
            rotate: 0,
            flip_horizontal: false,
            flip_vertical: false,
            crop_aspect: None,
            custom_crop: None,
            pad_aspect: None,
            pad_blur: false,
            auto_trim_border: false,
            auto_trim_tolerance: default_trim_tolerance(),
            corner_radius_percent: 0.0,
            frame_padding_px: 0,
            frame_gradient: FrameGradient::None,
            frame_style: FrameStyle::Plain,
            drop_shadow: false,
            grayscale: false,
            sharpen: false,
            auto_levels: false,
            filter_preset: ImageFilterPreset::None,
            filter_intensity: 1.0,
            lut_path: None,
            blur_sigma: 0.0,
            pixelate_block: 0,
            vignette_strength: 0.0,
            brightness: 0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
            exposure: 0.0,
            shadows: 0.0,
            highlights: 0.0,
            clarity: 0.0,
            grain_strength: 0.0,
            hue_shift: 0.0,
            split_tone: None,
            halation_strength: 0.0,
            chromatic_aberration_px: 0,
            dehaze: 0.0,
            border_px: 0,
            border_hex: default_bg_hex(),
            fine_rotate_deg: 0.0,
            tilt_shift: 0.0,
            color_splash_hue: None,
            color_splash_tolerance: 28.0,
            posterize_levels: 0,
            orton_glow: 0.0,
            sketch_strength: 0.0,
            halftone_dot_px: 0,
            radial_blur: 0.0,
            solarize_threshold: 0,
            emboss_strength: 0.0,
            oil_paint_radius: 0,
            thermal_strength: 0.0,
            dither_levels: 0,
            cyanotype_strength: 0.0,
            anaglyph_px: 0,
            neon_edges: 0.0,
            kaleidoscope: false,
            stencil_threshold: 0,
            scanlines: 0.0,
            channel_swap: ChannelSwapMode::None,
            auto_white_balance: false,
            light_leak: 0.0,
            qr_overlay: None,
            lens_distortion: 0.0,
            reflection_percent: 0,
            bloom_strength: 0.0,
            perspective_tilt: 0.0,
            mist_strength: 0.0,
            detail_enhance: 0.0,
            background_hex: default_bg_hex(),
            watermark: None,
            text_watermark: None,
            blur_regions: Vec::new(),
            remove_bg_color: None,
            remove_bg_tolerance: 24,
            replace_bg_image: None,
            extra_formats: Vec::new(),
            caption_text: None,
            duotone: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoSettings {
    pub target: VideoTarget,
    /// 1..=100 (mapped to CRF/CQ internally)
    pub quality: u8,
    pub use_hardware_accel: bool,
    pub resize: ResizeMode,
    pub never_upscale: bool,
    pub gif_fps: u8,
    pub audio_bitrate_kbps: u16,
    #[serde(default = "default_true")]
    pub strip_metadata: bool,
    /// Optional target max file size in MB (calculates bitrate from duration)
    #[serde(default)]
    pub target_size_mb: Option<f32>,
    #[serde(default)]
    pub trim_start_secs: Option<f64>,
    #[serde(default)]
    pub trim_end_secs: Option<f64>,
    #[serde(default)]
    pub mute_audio: bool,
    #[serde(default)]
    pub max_fps: Option<u8>,
    /// Playback speed multiplier (0.25..=4.0, default 1.0)
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// Clockwise rotation in degrees: 0, 90, 180, 270
    #[serde(default)]
    pub rotate: u16,
    #[serde(default)]
    pub flip_horizontal: bool,
    /// EBU R128 loudness normalization (-af loudnorm)
    #[serde(default)]
    pub normalize_loudness: bool,
    /// Optional audio sample rate (44100, 48000)
    #[serde(default)]
    pub sample_rate_hz: Option<u32>,
    /// Downmix audio to mono (-ac 1)
    #[serde(default)]
    pub mono: bool,
    /// Optional .srt / .vtt subtitle file to burn into video
    #[serde(default)]
    pub subtitle_path: Option<PathBuf>,
    /// Optional external audio file to replace / add soundtrack
    #[serde(default)]
    pub replace_audio_path: Option<PathBuf>,
    /// Optional PNG/SVG logo watermark overlay for videos
    #[serde(default)]
    pub watermark: Option<WatermarkSettings>,
    /// Optional text or diagonal tiled watermark overlay for videos (rendered via pure-Rust SVG)
    #[serde(default)]
    pub text_watermark: Option<TextWatermarkSettings>,
    /// Optional start time (seconds) when video watermark(s) become visible
    #[serde(default)]
    pub watermark_start_secs: Option<f64>,
    /// Optional end time (seconds) when video watermark(s) stop being visible
    #[serde(default)]
    pub watermark_end_secs: Option<f64>,
    /// Optional audio fade-in duration in seconds
    #[serde(default)]
    pub fade_in_secs: Option<f32>,
    /// Optional audio fade-out duration in seconds
    #[serde(default)]
    pub fade_out_secs: Option<f32>,
    /// Auto-trim leading and trailing silence (-45 dB threshold)
    #[serde(default)]
    pub trim_silence: bool,
    /// Playback mode: normal, reverse, or boomerang loop
    #[serde(default)]
    pub playback_mode: VideoPlaybackMode,
    /// Social aspect-ratio reframing with softly blurred background (9:16, 4:5, 1:1, 16:9)
    #[serde(default)]
    pub aspect_reframe: VideoAspectReframe,
    /// Fast lossless container remux (-c:v copy -c:a copy) with zero re-encoding
    #[serde(default)]
    pub remux_only: bool,
    /// FFT broadband voice noise reduction (highpass + lowpass + afftdn)
    #[serde(default)]
    pub denoise_audio: bool,
    /// Deinterlace interlaced footage (yadif)
    #[serde(default)]
    pub deinterlace: bool,
    /// Subtle unsharp mask for crisper video
    #[serde(default)]
    pub video_sharpen: bool,
    /// Audio volume gain adjustment in dB (-20.0..=20.0, 0.0 = off)
    #[serde(default)]
    pub audio_gain_db: f32,
    /// Optional FFmpeg-native video color grading preset
    #[serde(default)]
    pub color_filter: VideoColorFilter,
    /// Optional custom `.cube` 3D LUT file path (applied via FFmpeg `lut3d`)
    #[serde(default)]
    pub lut_path: Option<PathBuf>,
    /// Single-pass handheld video stabilization (FFmpeg `deshake`)
    #[serde(default)]
    pub stabilize: bool,
    /// When `aspect_reframe` is active, center-crop edge-to-edge instead of blur-padding
    #[serde(default)]
    pub reframe_crop: bool,
    /// Apply smooth black video fade-in / fade-out transitions synced with fade_in_secs / fade_out_secs
    #[serde(default)]
    pub video_fade: bool,
    /// Automatically detect and crop black letterbox/pillarbox bars via FFmpeg `cropdetect`
    #[serde(default)]
    pub auto_crop_black: bool,
    /// Speed-independent audio pitch shift in semitones (-12.0..=12.0, 0.0 = off)
    #[serde(default)]
    pub audio_pitch_semitones: f32,
    /// Apply subtle cinematic dark vignette to video (`vignette=PI/4`)
    #[serde(default)]
    pub video_vignette: bool,
    /// Flip video vertically (`vflip`)
    #[serde(default)]
    pub flip_vertical: bool,
    /// One-click studio audio EQ curve (podcast, bass_boost, treble_boost, telephone)
    #[serde(default)]
    pub audio_eq: AudioEqPreset,
    /// Optional bottom caption bar text rendered via pure-Rust SVG overlay on video
    #[serde(default)]
    pub caption_text: Option<String>,
    /// Video brightness adjustment (-1.0..=1.0, default 0.0)
    #[serde(default)]
    pub brightness: f32,
    /// Video contrast multiplier (0.2..=2.0, default 1.0)
    #[serde(default = "default_one")]
    pub contrast: f32,
    /// Video saturation multiplier (0.0..=3.0, default 1.0)
    #[serde(default = "default_one")]
    pub saturation: f32,
    /// Broadcast dynamic-range voice compressor (FFmpeg `acompressor`)
    #[serde(default)]
    pub audio_compress: bool,
    /// Convert video to crisp monochrome black-and-white (`hue=s=0`)
    #[serde(default)]
    pub video_grayscale: bool,
    /// Soft Gaussian B-roll blur sigma for video (0.0..=10.0)
    #[serde(default)]
    pub video_blur: f32,
    /// Seamless video loop multiplier (1..=10, default 1) via FFmpeg `-stream_loop`
    #[serde(default = "default_loop_count")]
    pub loop_count: u32,
    /// Analog cinema film grain strength for video (0.0..=1.0)
    #[serde(default)]
    pub video_grain: f32,
    /// 80 Hz broadcast high-pass rumble/wind filter (`highpass=f=80`)
    #[serde(default)]
    pub audio_highpass: bool,
    /// Spatial-temporal low-light video denoiser (`hqdn3d=1.5:1.5:6:6`)
    #[serde(default)]
    pub video_denoise: bool,
    /// 2.39:1 anamorphic widescreen cinema letterbox bars
    #[serde(default)]
    pub cinema_bars: bool,
    /// Stereo field widener (`extrastereo=m=1.6`)
    #[serde(default)]
    pub audio_stereo_widen: bool,
    /// Video midtone gamma curve adjustment (0.2..=3.0, default 1.0)
    #[serde(default = "default_one")]
    pub video_gamma: f32,
    /// Built-in FFmpeg LED/timelapse luminance deflicker filter (`deflicker`)
    #[serde(default)]
    pub video_deflicker: bool,
    /// Broadcast brickwall peak limiter (`alimiter=limit=0.95:attack=5:release=50`)
    #[serde(default)]
    pub audio_limiter: bool,
    /// Optional flexible custom crop region (normalized 0.0..=1.0)
    #[serde(default)]
    pub custom_crop: Option<NormalizedCrop>,
    /// Video color temperature warm/cool shift (-1.0..=1.0, default 0.0)
    #[serde(default)]
    pub video_temperature: f32,
    /// Video privacy mosaic pixelation block size (0 = off, 4..=48)
    #[serde(default)]
    pub video_pixelate: u32,
    /// Studio room ambience reverb (`aecho=0.8:0.88:60:0.4`)
    #[serde(default)]
    pub audio_reverb: bool,
    /// Broadcast voice noise gate (`agate=threshold=-35dB:ratio=4:attack=10:release=150`)
    #[serde(default)]
    pub audio_gate: bool,
    /// Instant color negative inversion (`negate`)
    #[serde(default)]
    pub video_negate: bool,
    /// Sobel edge-detect outline (`edgedetect=low=0.1:high=0.4`)
    #[serde(default)]
    pub video_edge_detect: bool,
    /// Vertical placement preset for burned-in subtitles (default `social_safe` for Reels/TikTok)
    #[serde(default)]
    pub subtitle_position: SubtitlePosition,
    /// Visual style preset for pure-Rust burned-in subtitles (default `viral_pill`)
    #[serde(default)]
    pub subtitle_style: SubtitleStyle,
    /// Font size as percentage of video height for burned-in subtitles (2.0..=10.0, default 4.2)
    #[serde(default = "default_subtitle_size")]
    pub subtitle_size_percent: f32,
    /// Optional subtitle timing offset in seconds (-30.0..=30.0)
    #[serde(default)]
    pub subtitle_offset_secs: f32,
    /// If true, soft-mux subtitles as a toggleable track instead of burning into video pixels
    #[serde(default)]
    pub subtitle_soft_mux: bool,
    /// Optional background music mix volume (0.05..=1.0). When set alongside `replace_audio_path`,
    /// mixes the external track underneath the original video audio instead of replacing it.
    #[serde(default)]
    pub mix_audio_volume: Option<f32>,
    /// Video hue rotation in degrees (-180.0..=180.0, via FFmpeg `hue=h=...`)
    #[serde(default)]
    pub video_hue_deg: f32,
    /// Dreamy frame-blended motion blur (`tblend=all_mode=average`)
    #[serde(default)]
    pub video_motion_blur: bool,
    /// Lush stereo audio chorus / lo-fi shimmer (`chorus=0.5:0.9:50:0.4:0.25:2`)
    #[serde(default)]
    pub audio_chorus: bool,
    /// Chromatic RGB split glitch pixel shift (`rgbashift=rh=px:bh=-px`, 0..=16)
    #[serde(default)]
    pub video_rgb_shift: u32,
    /// Crisp high-contrast black-and-white film noir (`format=gray,curves=preset=strong_contrast`)
    #[serde(default)]
    pub video_noir: bool,
    /// Classic underwater / muffled low-pass audio filter (`lowpass=f=600`)
    #[serde(default)]
    pub audio_muffle: bool,
    /// Enable word-by-word karaoke active-word highlight for burned-in subtitles
    #[serde(default)]
    pub subtitle_karaoke: bool,
    /// Accent hex color for karaoke active-word subtitle highlight (default "#facc15")
    #[serde(default = "default_subtitle_accent")]
    pub subtitle_accent_hex: String,
    /// Optional hex color for an animated top-edge viral video progress bar (e.g. "#6366f1")
    #[serde(default)]
    pub progress_bar_hex: Option<String>,
    /// Optional branded corner QR code overlay composited onto the video
    #[serde(default)]
    pub qr_overlay: Option<QrOverlaySettings>,
    /// Optional hex color for a live reactive bottom audio waveform overlay (e.g. "#6366f1")
    #[serde(default)]
    pub audio_wave_hex: Option<String>,
    /// Optional broadcast lower-third speaker/topic title card overlay
    #[serde(default)]
    pub lower_third: Option<LowerThirdSettings>,
    /// Automatic Wandel name, copyright, credit & custom tags stamped on output video/audio
    #[serde(default)]
    pub branding: MediaBrandingSettings,
}

fn default_subtitle_accent() -> String {
    "#facc15".into()
}

fn default_subtitle_size() -> f32 {
    4.2
}

fn default_loop_count() -> u32 {
    1
}

fn default_speed() -> f32 {
    1.0
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            target: VideoTarget::Video(VideoFormat::Mp4H264),
            quality: 75,
            use_hardware_accel: true,
            resize: ResizeMode::Original,
            never_upscale: true,
            gif_fps: 15,
            audio_bitrate_kbps: 192,
            strip_metadata: true,
            target_size_mb: None,
            trim_start_secs: None,
            trim_end_secs: None,
            mute_audio: false,
            max_fps: None,
            speed: 1.0,
            rotate: 0,
            flip_horizontal: false,
            normalize_loudness: false,
            sample_rate_hz: None,
            mono: false,
            subtitle_path: None,
            replace_audio_path: None,
            watermark: None,
            text_watermark: None,
            watermark_start_secs: None,
            watermark_end_secs: None,
            fade_in_secs: None,
            fade_out_secs: None,
            trim_silence: false,
            playback_mode: VideoPlaybackMode::Normal,
            aspect_reframe: VideoAspectReframe::None,
            remux_only: false,
            denoise_audio: false,
            deinterlace: false,
            video_sharpen: false,
            audio_gain_db: 0.0,
            color_filter: VideoColorFilter::None,
            lut_path: None,
            stabilize: false,
            reframe_crop: false,
            video_fade: false,
            auto_crop_black: false,
            audio_pitch_semitones: 0.0,
            video_vignette: false,
            flip_vertical: false,
            audio_eq: AudioEqPreset::None,
            caption_text: None,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            audio_compress: false,
            video_grayscale: false,
            video_blur: 0.0,
            loop_count: 1,
            video_grain: 0.0,
            audio_highpass: false,
            video_denoise: false,
            cinema_bars: false,
            audio_stereo_widen: false,
            video_gamma: 1.0,
            video_deflicker: false,
            audio_limiter: false,
            custom_crop: None,
            video_temperature: 0.0,
            video_pixelate: 0,
            audio_reverb: false,
            audio_gate: false,
            video_negate: false,
            video_edge_detect: false,
            subtitle_position: SubtitlePosition::SocialSafe,
            subtitle_style: SubtitleStyle::ViralPill,
            subtitle_size_percent: 4.2,
            subtitle_offset_secs: 0.0,
            subtitle_soft_mux: false,
            mix_audio_volume: None,
            video_hue_deg: 0.0,
            video_motion_blur: false,
            audio_chorus: false,
            video_rgb_shift: 0,
            video_noir: false,
            audio_muffle: false,
            subtitle_karaoke: false,
            subtitle_accent_hex: default_subtitle_accent(),
            progress_bar_hex: None,
            qr_overlay: None,
            audio_wave_hex: None,
            lower_third: None,
            branding: MediaBrandingSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputSettings {
    /// None = same folder as source file
    pub output_dir: Option<PathBuf>,
    /// Optional suffix appended before extension
    pub suffix: String,
    /// Optional rename template supporting {name}, {index}, {index:03}, {width}, {height}, {format}
    #[serde(default)]
    pub rename_template: String,
    /// Mirror dropped folder hierarchy inside custom output_dir
    #[serde(default)]
    pub preserve_folder_structure: bool,
    /// Never overwrite by default
    pub overwrite: bool,
    /// Safely move original file to OS Trash after successful conversion
    #[serde(default)]
    pub trash_originals: bool,
    /// Bundle all converted batch outputs into a single ZIP archive
    #[serde(default)]
    pub bundle_zip: bool,
}

/// Arbitrary user-defined `key = value` metadata tag embedded into Images, Videos, and Audio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomMetadataTag {
    pub key: String,
    pub value: String,
}

/// Default Wandel name, copyright, credit, and custom metadata tags stamped onto exports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaBrandingSettings {
    /// Embed Wandel name, copyright, credit & custom tags into exported videos/images/audio.
    #[serde(default = "default_true_branding")]
    pub embed_wandel_branding: bool,
    #[serde(default = "default_creator_name")]
    pub creator_name: String,
    #[serde(default = "default_copyright_notice")]
    pub copyright: String,
    #[serde(default = "default_credit_line")]
    pub credit: String,
    #[serde(default)]
    pub custom_tags: Vec<CustomMetadataTag>,
}

fn default_true_branding() -> bool {
    true
}
fn default_creator_name() -> String {
    "Wandel".into()
}
fn default_copyright_notice() -> String {
    "© Wandel".into()
}
fn default_credit_line() -> String {
    "Created with Wandel".into()
}

impl Default for MediaBrandingSettings {
    fn default() -> Self {
        Self {
            embed_wandel_branding: true,
            creator_name: default_creator_name(),
            copyright: default_copyright_notice(),
            credit: default_credit_line(),
            custom_tags: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionSettings {
    pub image: ImageSettings,
    pub video: VideoSettings,
    #[serde(default)]
    pub pdf: PdfSettings,
    pub output: OutputSettings,
    #[serde(default)]
    pub branding: MediaBrandingSettings,
    /// None = use all logical CPU cores
    pub max_cpu_threads: Option<usize>,
    /// None = adaptive concurrency based on CPU/GPU
    pub max_concurrent_videos: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    WebOptimized,
    HighQuality,
    SmallSize,
}

impl Preset {
    pub fn to_settings(self) -> ConversionSettings {
        match self {
            Preset::WebOptimized => ConversionSettings {
                image: ImageSettings {
                    format: ImageFormat::Webp,
                    quality: 82,
                    lossless: false,
                    resize: ResizeMode::MaxDimensions {
                        width: Some(1920),
                        height: None,
                    },
                    never_upscale: true,
                    strip_metadata: true,
                    ..Default::default()
                },
                video: VideoSettings {
                    target: VideoTarget::Video(VideoFormat::Mp4H264),
                    quality: 75,
                    use_hardware_accel: true,
                    resize: ResizeMode::MaxDimensions {
                        width: Some(1920),
                        height: Some(1080),
                    },
                    never_upscale: true,
                    gif_fps: 15,
                    audio_bitrate_kbps: 192,
                    strip_metadata: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            Preset::HighQuality => ConversionSettings {
                image: ImageSettings {
                    format: ImageFormat::Png,
                    quality: 95,
                    lossless: true,
                    resize: ResizeMode::Original,
                    never_upscale: true,
                    strip_metadata: false,
                    ..Default::default()
                },
                video: VideoSettings {
                    target: VideoTarget::Video(VideoFormat::Mp4H265),
                    quality: 90,
                    use_hardware_accel: true,
                    resize: ResizeMode::Original,
                    never_upscale: true,
                    gif_fps: 20,
                    audio_bitrate_kbps: 320,
                    strip_metadata: false,
                    ..Default::default()
                },
                ..Default::default()
            },
            Preset::SmallSize => ConversionSettings {
                image: ImageSettings {
                    format: ImageFormat::Avif,
                    quality: 65,
                    lossless: false,
                    resize: ResizeMode::MaxDimensions {
                        width: Some(1280),
                        height: None,
                    },
                    never_upscale: true,
                    strip_metadata: true,
                    ..Default::default()
                },
                video: VideoSettings {
                    target: VideoTarget::Video(VideoFormat::Mp4H265),
                    quality: 55,
                    use_hardware_accel: true,
                    resize: ResizeMode::MaxDimensions {
                        width: Some(1280),
                        height: Some(720),
                    },
                    never_upscale: true,
                    gif_fps: 12,
                    audio_bitrate_kbps: 128,
                    strip_metadata: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        }
    }
}

/// Computes target `(width, height)` for an image/video given its source size and `ResizeMode`.
/// Returns `None` if no resizing is needed.
pub fn compute_target_dimensions(
    src_w: u32,
    src_h: u32,
    mode: &ResizeMode,
    never_upscale: bool,
) -> Option<(u32, u32)> {
    if src_w == 0 || src_h == 0 {
        return None;
    }

    let (mut dst_w, mut dst_h) = match *mode {
        ResizeMode::Original => return None,
        ResizeMode::Percentage { percent } => {
            let factor = (percent / 100.0).clamp(0.01, 10.0);
            let w = ((src_w as f32) * factor).round().max(1.0) as u32;
            let h = ((src_h as f32) * factor).round().max(1.0) as u32;
            (w, h)
        }
        ResizeMode::MaxDimensions { width, height } => match (width, height) {
            (None, None) => return None,
            (Some(max_w), None) => {
                if never_upscale && src_w <= max_w {
                    return None;
                }
                let ratio = max_w as f64 / src_w as f64;
                (
                    max_w.max(1),
                    ((src_h as f64) * ratio).round().max(1.0) as u32,
                )
            }
            (None, Some(max_h)) => {
                if never_upscale && src_h <= max_h {
                    return None;
                }
                let ratio = max_h as f64 / src_h as f64;
                (
                    ((src_w as f64) * ratio).round().max(1.0) as u32,
                    max_h.max(1),
                )
            }
            (Some(max_w), Some(max_h)) => {
                let ratio_w = max_w as f64 / src_w as f64;
                let ratio_h = max_h as f64 / src_h as f64;
                let ratio = ratio_w.min(ratio_h);
                if never_upscale && ratio >= 1.0 {
                    return None;
                }
                (
                    ((src_w as f64) * ratio).round().max(1.0) as u32,
                    ((src_h as f64) * ratio).round().max(1.0) as u32,
                )
            }
        },
        ResizeMode::Exact {
            width,
            height,
            keep_aspect_ratio,
        } => {
            let target_w = width.max(1);
            let target_h = height.max(1);
            if keep_aspect_ratio {
                let ratio = (target_w as f64 / src_w as f64).min(target_h as f64 / src_h as f64);
                (
                    ((src_w as f64) * ratio).round().max(1.0) as u32,
                    ((src_h as f64) * ratio).round().max(1.0) as u32,
                )
            } else {
                (target_w, target_h)
            }
        }
    };

    if never_upscale && dst_w > src_w && dst_h > src_h {
        return None;
    }

    dst_w = dst_w.max(1);
    dst_h = dst_h.max(1);

    if dst_w == src_w && dst_h == src_h {
        None
    } else {
        Some((dst_w, dst_h))
    }
}

pub fn default_audio_target() -> AudioFormat {
    AudioFormat::Mp3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_target_dimensions_and_presets() {
        assert_eq!(
            compute_target_dimensions(0, 100, &ResizeMode::Percentage { percent: 50.0 }, true),
            None
        );
        assert_eq!(
            compute_target_dimensions(1000, 500, &ResizeMode::Original, true),
            None
        );
        assert_eq!(
            compute_target_dimensions(1000, 500, &ResizeMode::Percentage { percent: 50.0 }, true),
            Some((500, 250))
        );
        assert_eq!(
            compute_target_dimensions(
                1000,
                500,
                &ResizeMode::MaxDimensions {
                    width: Some(500),
                    height: None
                },
                true
            ),
            Some((500, 250))
        );
        assert_eq!(
            compute_target_dimensions(
                1000,
                500,
                &ResizeMode::MaxDimensions {
                    width: None,
                    height: Some(250)
                },
                true
            ),
            Some((500, 250))
        );
        assert_eq!(
            compute_target_dimensions(
                1000,
                500,
                &ResizeMode::Exact {
                    width: 400,
                    height: 400,
                    keep_aspect_ratio: true
                },
                true
            ),
            Some((400, 200))
        );
        assert_eq!(
            compute_target_dimensions(
                1000,
                500,
                &ResizeMode::Exact {
                    width: 400,
                    height: 400,
                    keep_aspect_ratio: false
                },
                false
            ),
            Some((400, 400))
        );

        assert_eq!(AspectCrop::Square1x1.ratio(), (1, 1));
        assert_eq!(AspectCrop::Landscape16x9.ratio(), (16, 9));
        assert_eq!(AspectCrop::Portrait9x16.ratio(), (9, 16));
        assert_eq!(AspectCrop::Standard4x3.ratio(), (4, 3));
        assert_eq!(AspectCrop::Photo3x2.ratio(), (3, 2));

        assert_eq!(VideoAspectReframe::None.target_dimensions(), None);
        assert_eq!(
            VideoAspectReframe::Portrait9x16.target_dimensions(),
            Some((1080, 1920))
        );
        assert_eq!(
            VideoAspectReframe::Portrait4x5.target_dimensions(),
            Some((1080, 1350))
        );
        assert_eq!(
            VideoAspectReframe::Square1x1.target_dimensions(),
            Some((1080, 1080))
        );
        assert_eq!(
            VideoAspectReframe::Landscape16x9.target_dimensions(),
            Some((1920, 1080))
        );

        assert_eq!(
            Preset::WebOptimized.to_settings().image.format,
            ImageFormat::Webp
        );
        assert_eq!(
            Preset::HighQuality.to_settings().image.format,
            ImageFormat::Png
        );
        assert_eq!(
            Preset::SmallSize.to_settings().image.format,
            ImageFormat::Avif
        );
        assert_eq!(default_audio_target(), AudioFormat::Mp3);
    }
}
