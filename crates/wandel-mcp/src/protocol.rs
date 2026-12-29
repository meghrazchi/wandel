use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL_VERSION: &str = "2025-03-26";
pub const SERVER_NAME: &str = "wandel-mcp";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    Number(i64),
    String(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct JsonRpcRequest {
    #[allow(dead_code)]
    pub jsonrpc: Option<String>,
    pub id: Option<RequestId>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: &'static str,
    pub id: RequestId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn ok(id: RequestId, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: RequestId, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// Returns the 6 cohesive, batch-first MCP tool definitions with strict JSON Schemas and MCP annotations.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "wandel_info",
            "description": "Return cached host hardware capabilities (CPU cores, FFmpeg/FFprobe availability, GPU hardware encoders) and all supported image, video, audio, and PDF formats. Instant and read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": {
                "title": "Wandel Hardware & Format Info",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_inspect",
            "description": "Inspect media files or entire folders in parallel: returns dimensions, duration, file size, media kind, PDF page count, and optionally detailed EXIF/codec metadata & GPS privacy warnings. Omit thumbnails by default to keep responses compact.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "inputs": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Absolute file or directory paths to inspect."
                    },
                    "detailed": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include detailed EXIF, GPS privacy warnings, and codec metadata entries."
                    },
                    "includeThumbnails": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include base64 preview thumbnails (false by default to save context tokens)."
                    }
                },
                "required": ["inputs"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Inspect Media Files",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_convert",
            "description": "Batch-convert images, videos, audio, and PDFs in parallel across all CPU cores and GPU hardware encoders. Accepts local file/folder paths via 'inputs', OR inline chat-attached files via 'inputBase64' (raw base64 or data URL) with optional 'inputName' and 'returnBase64: true' so chat attachments can be converted without disk access.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "inputs": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Absolute file or folder paths to convert (optional if inputBase64 is provided)."
                    },
                    "inputBase64": {
                        "type": "string",
                        "description": "Optional base64-encoded file bytes or data URL (e.g. 'data:image/png;base64,...') for converting chat-attached images or files without a disk path."
                    },
                    "inputName": {
                        "type": "string",
                        "description": "Optional filename with extension when using inputBase64 (e.g. 'screenshot.png'). Inferred from data URL MIME type if omitted."
                    },
                    "returnBase64": {
                        "type": "boolean",
                        "default": false,
                        "description": "Include base64 and dataUrl of converted outputs in the response (auto-enabled when using inputBase64 without outputDir)."
                    },
                    "to": {
                        "type": "string",
                        "description": "Target format: webp, jpg, png, avif, jxl, heic, gif, tiff, bmp, ico, mp4, h265, webm, av1, mov, mkv, avi, animated_webp, mp3, wav, aac, flac, opus."
                    },
                    "preset": {
                        "type": "string",
                        "enum": ["web", "high", "small"],
                        "description": "Quick preset applied before individual overrides."
                    },
                    "quality": { "type": "integer", "minimum": 1, "maximum": 100 },
                    "lossless": { "type": "boolean", "default": false },
                    "maxWidth": { "type": "integer", "minimum": 1 },
                    "maxHeight": { "type": "integer", "minimum": 1 },
                    "exactWidth": { "type": "integer", "minimum": 1, "description": "Exact target width in pixels (use with exactHeight)." },
                    "exactHeight": { "type": "integer", "minimum": 1, "description": "Exact target height in pixels (use with exactWidth)." },
                    "keepAspectRatio": { "type": "boolean", "default": true, "description": "Preserve aspect ratio when using exactWidth/exactHeight." },
                    "neverUpscale": { "type": "boolean", "default": true, "description": "Prevent enlarging media beyond its original dimensions." },
                    "percent": { "type": "number", "minimum": 1, "maximum": 400 },
                    "outputDir": { "type": "string", "description": "Optional output directory (defaults to same folder as each source file)." },
                    "suffix": { "type": "string", "default": "" },
                    "namingTemplate": { "type": "string", "description": "Optional filename template with tokens like {name}, {width}, {height}, {ext}." },
                    "preserveStructure": { "type": "boolean", "default": false, "description": "Preserve nested subfolder structure when outputDir is set." },
                    "overwrite": { "type": "boolean", "default": false },
                    "keepMetadata": { "type": "boolean", "default": false },
                    "noHw": { "type": "boolean", "default": false },
                    "threads": { "type": "integer", "minimum": 1 },
                    "targetKb": { "type": "integer", "minimum": 1, "description": "Target max image size in KB (binary searches quality)." },
                    "targetMb": { "type": "number", "minimum": 0.1, "description": "Target max video size in MB." },
                    "rotate": { "type": "integer", "enum": [0, 90, 180, 270] },
                    "flipH": { "type": "boolean", "default": false },
                    "flipV": { "type": "boolean", "default": false },
                    "crop": { "type": "string", "enum": ["1:1", "16:9", "9:16", "4:3", "3:2"] },
                    "padAspect": { "type": "string", "enum": ["1:1", "16:9", "9:16", "4:3", "3:2"], "description": "Pad image into aspect ratio without cropping." },
                    "customCrop": {
                        "type": "object",
                        "description": "Normalized custom crop rectangle (0.0..=1.0).",
                        "properties": {
                            "x": { "type": "number", "minimum": 0, "maximum": 1 },
                            "y": { "type": "number", "minimum": 0, "maximum": 1 },
                            "width": { "type": "number", "minimum": 0, "maximum": 1 },
                            "height": { "type": "number", "minimum": 0, "maximum": 1 }
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "autoTrim": { "type": "boolean", "default": false },
                    "trimTolerance": { "type": "integer", "minimum": 0, "maximum": 64, "default": 12 },
                    "cornerRadiusPercent": { "type": "number", "minimum": 0, "maximum": 50, "default": 0 },
                    "grayscale": { "type": "boolean", "default": false },
                    "sharpen": { "type": "boolean", "default": false },
                    "autoLevels": { "type": "boolean", "default": false },
                    "blurSigma": { "type": "number", "minimum": 0, "maximum": 20, "default": 0 },
                    "pixelateBlock": { "type": "integer", "minimum": 0, "maximum": 32, "default": 0 },
                    "vignetteStrength": { "type": "number", "minimum": 0, "maximum": 1, "default": 0 },
                    "brightness": { "type": "integer", "minimum": -100, "maximum": 100, "default": 0 },
                    "contrast": { "type": "number", "minimum": -100, "maximum": 100, "default": 0 },
                    "saturation": { "type": "number", "minimum": -100, "maximum": 100, "default": 0 },
                    "temperature": { "type": "number", "minimum": -100, "maximum": 100, "default": 0, "description": "White balance color temperature (-100 cool blue to +100 warm amber)." },
                    "tint": { "type": "number", "minimum": -100, "maximum": 100, "default": 0, "description": "White balance tint (-100 green to +100 magenta)." },
                    "exposure": { "type": "number", "minimum": -2.0, "maximum": 2.0, "default": 0, "description": "Exposure compensation in EV stops (-2.0 to +2.0)." },
                    "shadows": { "type": "number", "minimum": -100, "maximum": 100, "default": 0, "description": "Shadow tone recovery (-100 to +100)." },
                    "highlights": { "type": "number", "minimum": -100, "maximum": 100, "default": 0, "description": "Highlight tone recovery (-100 to +100)." },
                    "clarity": { "type": "number", "minimum": -100, "maximum": 100, "default": 0, "description": "Midtone local contrast / clarity (-100 to +100)." },
                    "grainStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Analog monochrome film grain strength (0.0 to 1.0)." },
                    "hueShift": { "type": "number", "minimum": -180.0, "maximum": 180.0, "default": 0.0, "description": "Hue rotation in degrees (-180 to +180)." },
                    "halationStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "35mm analog film halation / warm highlight bloom strength (0.0 to 1.0)." },
                    "chromaticAberrationPx": { "type": "integer", "minimum": 0, "maximum": 12, "default": 0, "description": "Horizontal RGB chromatic aberration fringe offset in pixels (0 to 12)." },
                    "dehaze": { "type": "number", "minimum": 0.0, "maximum": 100.0, "default": 0.0, "description": "Atmospheric dehaze / haze removal strength (0 to 100)." },
                    "borderPx": { "type": "integer", "minimum": 0, "maximum": 400, "default": 0, "description": "Solid gallery mat border thickness in pixels around images (0 to 400)." },
                    "borderHex": { "type": "string", "default": "#ffffff", "description": "Hex color for solid gallery mat border (e.g. '#ffffff' or '#111111')." },
                    "fineRotateDeg": { "type": "number", "minimum": -45.0, "maximum": 45.0, "default": 0.0, "description": "Fine horizon-leveling rotation angle in degrees (-45 to +45) with auto inscribed crop." },
                    "tiltShift": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Tilt-shift miniature horizontal depth blur strength (0.0 to 1.0)." },
                    "colorSplashHue": { "type": "number", "minimum": 0.0, "maximum": 360.0, "description": "Optional selective color splash target hue in degrees (0 to 360); desaturates all other hues." },
                    "colorSplashTolerance": { "type": "number", "minimum": 5.0, "maximum": 90.0, "default": 28.0, "description": "Hue tolerance window in degrees (5 to 90) for colorSplashHue." },
                    "posterizeLevels": { "type": "integer", "minimum": 0, "maximum": 16, "default": 0, "description": "Posterize bit-depth quantization levels (0 = off, 2 to 16)." },
                    "ortonGlow": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Orton dreamy photographic glow strength (0.0 to 1.0)." },
                    "sketchStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Charcoal ink edge-detection sketch blend strength (0.0 to 1.0)." },
                    "halftoneDotPx": { "type": "integer", "minimum": 0, "maximum": 24, "default": 0, "description": "Print/comic circular halftone dot-screen cell size in pixels (0 = off, 4 to 24)." },
                    "radialBlur": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Radial center-outward action zoom blur strength (0.0 to 1.0)." },
                    "solarizeThreshold": { "type": "integer", "minimum": 0, "maximum": 224, "default": 0, "description": "Analog darkroom Sabattier solarize threshold (0 = off, 32 to 224)." },
                    "embossStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Directional 3D relief emboss blend strength (0.0 to 1.0)." },
                    "oilPaintRadius": { "type": "integer", "minimum": 0, "maximum": 6, "default": 0, "description": "Artistic painterly oil-paint brush radius in pixels (0 = off, 1 to 6)." },
                    "thermalStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "False-color Ironbow/Inferno thermal heatmap blend strength (0.0 to 1.0)." },
                    "ditherLevels": { "type": "integer", "minimum": 0, "maximum": 16, "default": 0, "description": "Floyd-Steinberg retro error-diffusion dithering levels per channel (0 = off, 2 to 16)." },
                    "cyanotypeStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Prussian-blue photographic cyanotype blueprint toning strength (0.0 to 1.0)." },
                    "anaglyphPx": { "type": "integer", "minimum": 0, "maximum": 24, "default": 0, "description": "Horizontal red/cyan 3D anaglyph stereoscopic pixel shift (0 = off, 2 to 24)." },
                    "neonEdges": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Electric cyan/magenta Sobel neon edge glow blend strength (0.0 to 1.0)." },
                    "kaleidoscope": { "type": "boolean", "default": false, "description": "Apply 4-way symmetrical kaleidoscope mirror to images." },
                    "stencilThreshold": { "type": "integer", "minimum": 0, "maximum": 224, "default": 0, "description": "1-bit graphic stencil cutout threshold (0 = off, 32 to 224)." },
                    "scanlines": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Retro CRT horizontal scanlines blend strength (0.0 to 1.0)." },
                    "channelSwap": { "type": "string", "enum": ["none", "rbg", "grb", "bgr", "infrared"], "default": "none", "description": "RGB channel permutation or Kodak Aerochrome false-color infrared look." },
                    "autoWhiteBalance": { "type": "boolean", "default": false, "description": "Gray-World automatic white-balance color-cast neutralizer for images." },
                    "lightLeak": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "35mm analog warm film-edge light leak glow strength (0.0 to 1.0)." },
                    "lensDistortion": { "type": "number", "minimum": -1.0, "maximum": 1.0, "default": 0.0, "description": "Radial barrel/pincushion lens distortion for images (-1.0 de-fish to +1.0 fisheye)." },
                    "reflectionPercent": { "type": "integer", "minimum": 0, "maximum": 50, "default": 0, "description": "Glossy floor mirror reflection height as % of image height (0 = off, 5 to 50)." },
                    "bloomStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Cinematic highlight bloom glow strength for images (0.0 to 1.0)." },
                    "mistStrength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Cinema Black Pro-Mist highlight diffusion & shadow lift for images (0.0 to 1.0)." },
                    "detailEnhance": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Adaptive local contrast / micro-detail enhance for images (0.0 to 1.0)." },
                    "perspectiveTilt": { "type": "number", "minimum": -1.0, "maximum": 1.0, "default": 0.0, "description": "Horizontal 3D perspective trapezoid tilt for images (-1.0 left to +1.0 right)." },
                    "audioWaveHex": { "type": "string", "description": "Optional hex color for a live reactive bottom audio waveform overlay on video (e.g. '#6366f1')." },
                    "padBlur": { "type": "boolean", "default": false, "description": "When padAspect is set, fill padded bars with a zoom-blurred darkened copy of the image." },
                    "lowerThird": {
                        "type": "object",
                        "description": "Broadcast lower-third speaker/topic title card burned onto video.",
                        "properties": {
                            "title": { "type": "string" },
                            "subtitle": { "type": "string" },
                            "accentHex": { "type": "string", "default": "#6366f1" },
                            "startSecs": { "type": "number", "minimum": 0.0, "default": 0.5 },
                            "durationSecs": { "type": "number", "minimum": 0.5, "maximum": 120.0, "default": 5.0 }
                        },
                        "required": ["title"]
                    },
                    "qrOverlay": {
                        "type": "object",
                        "description": "Optional branded corner QR code overlay stamped onto exported images or videos.",
                        "properties": {
                            "content": { "type": "string" },
                            "position": { "type": "string", "enum": ["top_left", "top_center", "top_right", "middle_left", "center", "middle_right", "bottom_left", "bottom_center", "bottom_right"], "default": "bottom_right" },
                            "scalePercent": { "type": "number", "minimum": 6.0, "maximum": 45.0, "default": 16.0 },
                            "marginPx": { "type": "integer", "minimum": 0, "default": 24 },
                            "darkHex": { "type": "string", "default": "#111827" },
                            "lightHex": { "type": "string", "default": "#ffffff" },
                            "frameLabel": { "type": "string" }
                        },
                        "required": ["content"]
                    },
                    "customCrop": {
                        "type": "object",
                        "description": "Flexible normalized crop region for images ({x, y, width, height} in 0.0..=1.0).",
                        "properties": {
                            "x": { "type": "number", "minimum": 0.0, "maximum": 0.95 },
                            "y": { "type": "number", "minimum": 0.0, "maximum": 0.95 },
                            "width": { "type": "number", "minimum": 0.05, "maximum": 1.0 },
                            "height": { "type": "number", "minimum": 0.05, "maximum": 1.0 }
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "splitTone": {
                        "type": "object",
                        "description": "Cinematic split-toning (shadowHex, highlightHex, optional strength 0.0..=1.0).",
                        "properties": {
                            "shadowHex": { "type": "string" },
                            "highlightHex": { "type": "string" },
                            "strength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.5 }
                        },
                        "required": ["shadowHex", "highlightHex"]
                    },
                    "backgroundHex": { "type": "string", "description": "Hex fill color for transparent pixels when encoding to JPG/BMP (default #ffffff)." },
                    "filter": { "type": "string", "enum": ["none", "clarendon", "juno", "valencia", "gingham", "lark", "ludwig", "lofi", "xpro2", "sierra", "aden", "g6_brew", "smooth_retouch", "cozy", "super8", "s5_tonal", "manga", "time_warp", "sepia", "warm", "cool", "vintage", "bw", "invert"] },
                    "filterIntensity": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 1.0, "description": "Filter blend strength from 0.0 (original) to 1.0 (full effect)." },
                    "lutPath": { "type": "string", "description": "Optional path to a standard Adobe/DaVinci .cube 3D LUT file for image and video color grading." },
                    "videoFilter": { "type": "string", "enum": ["none", "cinematic", "vintage", "vivid", "warm", "cool", "bw_tonal", "super8"], "default": "none", "description": "Optional FFmpeg-native video color look." },
                    "framePaddingPx": { "type": "integer", "minimum": 0, "maximum": 160, "default": 0 },
                    "frameGradient": { "type": "string", "enum": ["none", "indigo", "sunset", "ocean", "emerald", "midnight"] },
                    "frameStyle": { "type": "string", "enum": ["plain", "browser_light", "browser_dark", "polaroid", "film_strip"], "default": "plain", "description": "Optional mockup window chrome (browser_light/browser_dark), Polaroid border, or 35mm film strip." },
                    "dropShadow": { "type": "boolean", "default": false },
                    "watermark": {
                        "type": "object",
                        "description": "Optional PNG/SVG logo watermark overlay for images.",
                        "properties": {
                            "imagePath": { "type": "string" },
                            "opacity": { "type": "number", "minimum": 0.1, "maximum": 1.0, "default": 0.8 },
                            "scalePercent": { "type": "number", "minimum": 3, "maximum": 80, "default": 18 },
                            "marginPx": { "type": "integer", "minimum": 0, "default": 24 },
                            "position": { "type": "string", "enum": ["top_left", "top_center", "top_right", "middle_left", "center", "middle_right", "bottom_left", "bottom_center", "bottom_right", "custom"], "default": "bottom_right" },
                            "customX": { "type": "number", "minimum": 0, "maximum": 1 },
                            "customY": { "type": "number", "minimum": 0, "maximum": 1 }
                        },
                        "required": ["imagePath"]
                    },
                    "mute": { "type": "boolean", "default": false },
                    "fps": { "type": "integer", "minimum": 1, "maximum": 120 },
                    "gifFps": { "type": "integer", "minimum": 1, "maximum": 30, "default": 15 },
                    "audioBitrateKbps": { "type": "integer", "minimum": 32, "maximum": 512, "default": 192 },
                    "sampleRateHz": { "type": "integer", "minimum": 8000, "maximum": 96000 },
                    "mono": { "type": "boolean", "default": false },
                    "subtitlePath": { "type": "string", "description": "Optional .srt or .vtt subtitle file path to burn into video (pure-Rust renderer, works without libass)." },
                    "subtitlePosition": { "type": "string", "enum": ["social_safe", "bottom", "center", "top"], "default": "social_safe", "description": "Burned-in subtitle vertical placement (social_safe keeps captions above Instagram Reels / TikTok bottom UI)." },
                    "subtitleStyle": { "type": "string", "enum": ["viral_pill", "bold_yellow", "clean_outline", "minimal"], "default": "viral_pill", "description": "Burned-in subtitle creator visual preset." },
                    "subtitleSizePercent": { "type": "number", "minimum": 2.0, "maximum": 10.0, "default": 4.2, "description": "Burned-in subtitle font size as percentage of video height." },
                    "subtitleOffsetSecs": { "type": "number", "minimum": -60.0, "maximum": 60.0, "default": 0.0, "description": "Subtitle timing sync offset in seconds (negative = earlier, positive = later)." },
                    "subtitleSoftMux": { "type": "boolean", "default": false, "description": "Also soft-mux the subtitle file as a toggleable track (mov_text for MP4/MOV, srt for MKV)." },
                    "replaceAudioPath": { "type": "string", "description": "Optional external audio file path to replace or add as soundtrack." },
                    "mixAudioVolume": { "type": "number", "minimum": 0.05, "maximum": 1.0, "description": "When set alongside replaceAudioPath, mixes the external audio underneath original video audio at this volume (0.05 to 1.0) instead of replacing it." },
                    "fadeInSecs": { "type": "number", "minimum": 0, "maximum": 30 },
                    "fadeOutSecs": { "type": "number", "minimum": 0, "maximum": 30 },
                    "videoWatermark": {
                        "type": "object",
                        "description": "Optional PNG/SVG logo watermark overlay for videos.",
                        "properties": {
                            "imagePath": { "type": "string" },
                            "opacity": { "type": "number", "minimum": 0.1, "maximum": 1.0, "default": 0.8 },
                            "scalePercent": { "type": "number", "minimum": 3, "maximum": 80, "default": 18 },
                            "marginPx": { "type": "integer", "minimum": 0, "default": 24 },
                            "position": { "type": "string", "enum": ["top_left", "top_center", "top_right", "middle_left", "center", "middle_right", "bottom_left", "bottom_center", "bottom_right", "custom"], "default": "bottom_right" },
                            "customX": { "type": "number", "minimum": 0, "maximum": 1 },
                            "customY": { "type": "number", "minimum": 0, "maximum": 1 }
                        },
                        "required": ["imagePath"]
                    },
                    "videoTextWatermark": {
                        "type": "object",
                        "description": "Optional positioned or diagonal-tiled text watermark overlay for videos (rendered via pure-Rust SVG).",
                        "properties": {
                            "text": { "type": "string" },
                            "fontSizePercent": { "type": "number", "minimum": 1.5, "maximum": 20.0, "default": 4.5 },
                            "color": { "type": "string", "default": "#ffffff" },
                            "opacity": { "type": "number", "minimum": 0.1, "maximum": 1.0, "default": 0.85 },
                            "marginPx": { "type": "integer", "minimum": 0, "default": 24 },
                            "position": { "type": "string", "enum": ["top_left", "top_center", "top_right", "middle_left", "center", "middle_right", "bottom_left", "bottom_center", "bottom_right", "custom"], "default": "bottom_right" },
                            "tiled": { "type": "boolean", "default": false },
                            "customX": { "type": "number", "minimum": 0, "maximum": 1 },
                            "customY": { "type": "number", "minimum": 0, "maximum": 1 }
                        },
                        "required": ["text"]
                    },
                    "watermarkStartSecs": { "type": "number", "minimum": 0, "description": "Optional start time in seconds when video watermark(s) appear." },
                    "watermarkEndSecs": { "type": "number", "minimum": 0, "description": "Optional end time in seconds when video watermark(s) disappear." },
                    "trimStart": { "type": "number", "minimum": 0 },
                    "trimEnd": { "type": "number", "minimum": 0 },
                    "speed": { "type": "number", "minimum": 0.25, "maximum": 4.0, "default": 1.0 },
                    "gainDb": { "type": "number", "minimum": -20.0, "maximum": 20.0, "default": 0.0 },
                    "videoReframe": { "type": "string", "enum": ["none", "9:16", "4:5", "1:1", "16:9"] },
                    "playbackMode": { "type": "string", "enum": ["normal", "reverse", "boomerang"] },
                    "remux": { "type": "boolean", "default": false, "description": "Lossless container stream-copy (-c copy) with zero re-encoding." },
                    "denoiseAudio": { "type": "boolean", "default": false },
                    "normalizeAudio": { "type": "boolean", "default": false, "description": "Normalize audio loudness to EBU R128 (-16 LUFS)." },
                    "trimSilence": { "type": "boolean", "default": false, "description": "Trim leading and trailing silence on audio exports." },
                    "deinterlace": { "type": "boolean", "default": false },
                    "videoSharpen": { "type": "boolean", "default": false },
                    "stabilize": { "type": "boolean", "default": false, "description": "Single-pass handheld video stabilization (FFmpeg deshake)." },
                    "reframeCrop": { "type": "boolean", "default": false, "description": "Center-crop video edge-to-edge instead of blur-padding when videoReframe is set." },
                    "videoFade": { "type": "boolean", "default": false, "description": "Sync smooth black video fade-in/fade-out with fadeInSecs / fadeOutSecs." },
                    "autoCropBlack": { "type": "boolean", "default": false, "description": "Automatically detect and crop black letterbox/pillarbox bars via FFmpeg cropdetect." },
                    "audioPitchSemitones": { "type": "number", "minimum": -12.0, "maximum": 12.0, "default": 0.0, "description": "Speed-independent audio pitch shift in semitones (-12 to +12)." },
                    "videoVignette": { "type": "boolean", "default": false, "description": "Apply subtle cinematic dark vignette to video." },
                    "audioEq": { "type": "string", "enum": ["none", "podcast", "bass_boost", "treble_boost", "telephone"], "default": "none", "description": "One-click studio audio EQ curve." },
                    "videoCaption": { "type": "string", "description": "Optional bottom caption bar text overlaid on video." },
                    "videoBrightness": { "type": "number", "minimum": -1.0, "maximum": 1.0, "default": 0.0, "description": "Video brightness adjustment (-1.0 to +1.0)." },
                    "videoContrast": { "type": "number", "minimum": 0.2, "maximum": 2.0, "default": 1.0, "description": "Video contrast multiplier (0.2 to 2.0)." },
                    "videoSaturation": { "type": "number", "minimum": 0.0, "maximum": 3.0, "default": 1.0, "description": "Video saturation multiplier (0.0 to 3.0)." },
                    "audioCompress": { "type": "boolean", "default": false, "description": "Apply broadcast dynamic range compressor (FFmpeg acompressor) to audio." },
                    "videoGrayscale": { "type": "boolean", "default": false, "description": "Render video in monochrome grayscale (hue=s=0)." },
                    "videoBlur": { "type": "number", "minimum": 0.0, "maximum": 20.0, "default": 0.0, "description": "Gaussian blur sigma for B-roll or privacy video backgrounds (0.0 to 20.0)." },
                    "loopCount": { "type": "integer", "minimum": 1, "maximum": 10, "default": 1, "description": "Seamless video loop multiplier (1 to 10)." },
                    "videoGrain": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.0, "description": "Analog cinema film grain strength for video (0.0 to 1.0)." },
                    "audioHighpass": { "type": "boolean", "default": false, "description": "Apply 80 Hz broadcast high-pass rumble/wind filter (highpass=f=80)." },
                    "videoDenoise": { "type": "boolean", "default": false, "description": "Apply spatial-temporal low-light video denoiser (hqdn3d)." },
                    "cinemaBars": { "type": "boolean", "default": false, "description": "Add 2.39:1 anamorphic widescreen cinema letterbox bars." },
                    "audioStereoWiden": { "type": "boolean", "default": false, "description": "Apply stereo field widener (extrastereo=m=1.6)." },
                    "videoGamma": { "type": "number", "minimum": 0.2, "maximum": 3.0, "default": 1.0, "description": "Video midtone gamma curve adjustment (0.2 to 3.0)." },
                    "videoDeflicker": { "type": "boolean", "default": false, "description": "Apply built-in FFmpeg LED/timelapse luminance deflicker filter." },
                    "audioLimiter": { "type": "boolean", "default": false, "description": "Apply broadcast brickwall peak limiter (alimiter) to prevent clipping." },
                    "videoTemperature": { "type": "number", "minimum": -1.0, "maximum": 1.0, "default": 0.0, "description": "Video color temperature warm/cool shift (-1.0 to +1.0)." },
                    "videoPixelate": { "type": "integer", "minimum": 0, "maximum": 48, "default": 0, "description": "Video privacy mosaic pixelation block size (0 = off, 4 to 48)." },
                    "audioReverb": { "type": "boolean", "default": false, "description": "Apply subtle studio room ambience reverb (aecho) to audio." },
                    "audioGate": { "type": "boolean", "default": false, "description": "Apply broadcast voice noise gate (agate) to silence background noise between phrases." },
                    "videoNegate": { "type": "boolean", "default": false, "description": "Invert video colors (negate)." },
                    "videoEdgeDetect": { "type": "boolean", "default": false, "description": "Render video as Sobel edge-detect outline (edgedetect)." },
                    "videoHueDeg": { "type": "number", "minimum": -180.0, "maximum": 180.0, "default": 0.0, "description": "Video hue rotation in degrees (-180 to 180)." },
                    "videoMotionBlur": { "type": "boolean", "default": false, "description": "Apply dreamy frame-blended motion blur to video (tblend)." },
                    "audioChorus": { "type": "boolean", "default": false, "description": "Apply lush stereo audio chorus / lo-fi shimmer (chorus)." },
                    "videoRgbShift": { "type": "integer", "minimum": 0, "maximum": 16, "default": 0, "description": "Chromatic RGB split glitch pixel shift for video (0 = off, 1 to 16)." },
                    "videoNoir": { "type": "boolean", "default": false, "description": "Crisp high-contrast black-and-white film noir look for video." },
                    "audioMuffle": { "type": "boolean", "default": false, "description": "Classic underwater / muffled low-pass audio filter (lowpass=f=600)." },
                    "subtitleKaraoke": { "type": "boolean", "default": false, "description": "Enable word-by-word karaoke active-word highlight for burned-in subtitles." },
                    "subtitleAccentHex": { "type": "string", "default": "#facc15", "description": "Accent hex color for karaoke active-word highlight." },
                    "progressBarHex": { "type": "string", "description": "Optional hex color (e.g. #6366f1) for an animated top-edge viral video progress bar." },
                    "videoCrop": {
                        "type": "object",
                        "description": "Flexible normalized crop region for videos ({x, y, width, height} in 0.0..=1.0).",
                        "properties": {
                            "x": { "type": "number", "minimum": 0.0, "maximum": 0.95 },
                            "y": { "type": "number", "minimum": 0.0, "maximum": 0.95 },
                            "width": { "type": "number", "minimum": 0.05, "maximum": 1.0 },
                            "height": { "type": "number", "minimum": 0.05, "maximum": 1.0 }
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "pdfDpi": { "type": "integer", "minimum": 72, "maximum": 300, "default": 150, "description": "Rasterization DPI when converting PDF pages to images." },
                    "pdfPageRange": { "type": "string", "description": "1-based page range when converting PDF pages to images (e.g. '1-3,5')." },
                    "bundleZip": { "type": "boolean", "default": false },
                    "trashOriginals": { "type": "boolean", "default": false },
                    "textWatermark": { "type": "string", "description": "Optional text watermark overlay for images." },
                    "textWatermarkColor": { "type": "string", "default": "#ffffff" },
                    "textWatermarkOpacity": { "type": "number", "minimum": 0.1, "maximum": 1.0, "default": 0.75 },
                    "textWatermarkSizePercent": { "type": "number", "minimum": 1.5, "maximum": 20, "default": 4.5 },
                    "textWatermarkMarginPx": { "type": "integer", "minimum": 0, "default": 24 },
                    "textWatermarkPosition": { "type": "string", "enum": ["top_left", "top_center", "top_right", "middle_left", "center", "middle_right", "bottom_left", "bottom_center", "bottom_right", "custom"], "default": "bottom_right" },
                    "textWatermarkX": { "type": "number", "minimum": 0, "maximum": 1 },
                    "textWatermarkY": { "type": "number", "minimum": 0, "maximum": 1 },
                    "tiledWatermark": { "type": "boolean", "default": false, "description": "Tile textWatermark diagonally across the entire image." },
                    "removeBgColor": { "type": "string", "description": "Remove solid background color ('auto' samples 4 corners, or '#RRGGBB')." },
                    "removeBgTolerance": { "type": "integer", "minimum": 0, "maximum": 120, "default": 24 },
                    "replaceBgImage": { "type": "string", "description": "Optional background photo path to composite behind the subject (Green Screen / BG Replace)." },
                    "alsoFormats": {
                        "type": "array",
                        "description": "Additional image formats to export simultaneously from a single decode (e.g. ['avif', 'jpg']).",
                        "items": { "type": "string" }
                    },
                    "caption": { "type": "string", "description": "Optional bottom caption bar text rendered below images." },
                    "duotone": {
                        "type": "array",
                        "minItems": 2,
                        "maxItems": 2,
                        "items": { "type": "string" },
                        "description": "Optional duotone color grading pair [shadowHex, highlightHex]."
                    },
                    "blurRegions": {
                        "type": "array",
                        "description": "Optional normalized privacy redaction blur boxes [{x, y, width, height}] (0.0..=1.0).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "x": { "type": "number", "minimum": 0, "maximum": 1 },
                                "y": { "type": "number", "minimum": 0, "maximum": 1 },
                                "width": { "type": "number", "minimum": 0, "maximum": 1 },
                                "height": { "type": "number", "minimum": 0, "maximum": 1 }
                            },
                            "required": ["x", "y", "width", "height"]
                        }
                    },
                    "dryRun": { "type": "boolean", "default": false, "description": "Preview planned outputs without writing or modifying any files." }
                },
                "additionalProperties": false
            },
            "annotations": {
                "title": "Parallel Batch Media Convert",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_pdf_ops",
            "description": "100% pure-Rust offline PDF toolkit: merge images to PDF, concatenate PDFs, split/extract pages, compress, rotate, reorder, stamp watermark text, add page numbers, extract embedded images, or scrub identifying metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": [
                            "merge_images",
                            "concat",
                            "split",
                            "compress",
                            "rotate",
                            "reorder",
                            "stamp",
                            "number",
                            "extract_images",
                            "scrub_metadata",
                            "extract_text",
                            "dark_mode",
                            "extract_markdown",
                            "two_up",
                            "four_up",
                            "set_metadata",
                            "remove_blank_pages",
                            "search",
                            "interleave",
                            "organize",
                            "crop_margins",
                            "booklet",
                            "normalize_size",
                            "poster_tile",
                            "header_footer",
                            "grayscale",
                            "bates_number",
                            "stamp_logo",
                            "add_margins",
                            "stamp_qr",
                            "strip_annotations",
                            "crop_box",
                            "split_odd_even",
                            "duplicate_pages",
                            "split_chunks",
                            "insert_blanks",
                            "add_cover",
                            "to_long_image",
                            "scan_qr",
                            "diff",
                            "redact",
                            "extract_links",
                            "extract_bookmarks",
                            "set_bookmarks"
                        ]
                    },
                    "input": { "type": "string", "description": "Single input PDF path (for split, compress, rotate, reorder, organize, stamp, number, extract_images, scrub_metadata, search, remove_blank_pages, set_metadata, diff, redact)." },
                    "secondInput": { "type": "string", "description": "Second input PDF path for action='diff' (alternatively pass both in 'inputs')." },
                    "boxes": {
                        "type": "array",
                        "description": "Normalized redaction rectangles ({x, y, width, height} in 0.0..=1.0) for action='redact'.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "x": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                "y": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                                "width": { "type": "number", "minimum": 0.01, "maximum": 1.0 },
                                "height": { "type": "number", "minimum": 0.01, "maximum": 1.0 }
                            },
                            "required": ["x", "y", "width", "height"]
                        }
                    },
                    "inputs": { "type": "array", "items": { "type": "string" }, "description": "Ordered input paths (for merge_images, concat, or interleave [odd, even])." },
                    "output": { "type": "string", "description": "Output PDF file path (or output directory for extract_images; omitted for search)." },
                    "pages": { "type": "string", "description": "1-based page range or ordered list, e.g. '1-3,5' or '3,1-2'." },
                    "plan": {
                        "type": "array",
                        "description": "Ordered page operations for action='organize' (reorder, rotate, duplicate, or omit pages in one lossless pass).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "sourcePage": { "type": "integer", "minimum": 1 },
                                "rotate": { "type": "integer", "enum": [0, 90, 180, 270], "default": 0 }
                            },
                            "required": ["sourcePage"]
                        }
                    },
                    "degrees": { "type": "integer", "enum": [90, 180, 270], "default": 90 },
                    "dpi": { "type": "integer", "minimum": 72, "maximum": 300, "default": 120 },
                    "quality": { "type": "integer", "minimum": 25, "maximum": 95, "default": 70 },
                    "pageFit": { "type": "string", "enum": ["fit", "a4", "letter"], "default": "fit" },
                    "text": { "type": "string", "description": "Watermark stamp text (for stamp), page number format (for number), or search query (for search)." },
                    "title": { "type": "string", "description": "Document /Title metadata (for set_metadata)." },
                    "author": { "type": "string", "description": "Document /Author metadata (for set_metadata)." },
                    "subject": { "type": "string", "description": "Document /Subject metadata (for set_metadata)." },
                    "keywords": { "type": "string", "description": "Document /Keywords metadata (for set_metadata)." },
                    "threshold": { "type": "number", "minimum": 0.5, "maximum": 1.0, "default": 0.995, "description": "Blank-page near-white pixel ratio threshold for remove_blank_pages." },
                    "marginPt": { "type": "number", "minimum": 0, "maximum": 144, "default": 18, "description": "Padding in PDF points to preserve around detected content for action='crop_margins'." },
                    "cols": { "type": "integer", "minimum": 1, "maximum": 6, "default": 2, "description": "Horizontal tile columns for action='poster_tile'." },
                    "rows": { "type": "integer", "minimum": 1, "maximum": 6, "default": 2, "description": "Vertical tile rows for action='poster_tile'." },
                    "header": { "type": "string", "description": "Top header text for action='header_footer' (supports {n} and {total})." },
                    "footer": { "type": "string", "description": "Bottom footer text for action='header_footer' (supports {n} and {total})." },
                    "prefix": { "type": "string", "default": "DOC-", "description": "Prefix for action='bates_number' (e.g. 'EXHIBIT-')." },
                    "startNum": { "type": "integer", "minimum": 0, "default": 1, "description": "Starting sequence number for action='bates_number'." },
                    "digits": { "type": "integer", "minimum": 1, "maximum": 12, "default": 6, "description": "Zero-padding digit width for action='bates_number'." },
                    "logoPath": { "type": "string", "description": "Path to PNG, SVG, WebP, or JPG logo/signature image for action='stamp_logo'." },
                    "scalePercent": { "type": "number", "minimum": 2.0, "maximum": 95.0, "default": 18.0, "description": "Logo width as percentage of page width for action='stamp_logo'." },
                    "position": { "type": "string", "enum": ["top_left", "top_right", "center", "bottom_left", "bottom_right"], "default": "bottom_right", "description": "Corner/center placement for action='stamp_logo'." },
                    "leftPt": { "type": "number", "minimum": 0.0, "maximum": 500.0, "default": 36.0, "description": "Left margin in PDF points for action='add_margins'." },
                    "rightPt": { "type": "number", "minimum": 0.0, "maximum": 500.0, "default": 0.0, "description": "Right margin in PDF points for action='add_margins'." },
                    "topPt": { "type": "number", "minimum": 0.0, "maximum": 500.0, "default": 0.0, "description": "Top margin in PDF points for action='add_margins'." },
                    "bottomPt": { "type": "number", "minimum": 0.0, "maximum": 500.0, "default": 0.0, "description": "Bottom margin in PDF points for action='add_margins'." },
                    "sizePt": { "type": "number", "minimum": 36.0, "maximum": 220.0, "default": 72.0, "description": "QR code width/height in PDF points for action='stamp_qr'." },
                    "cropBox": {
                        "type": "object",
                        "description": "Normalized top-left crop region ({x, y, width, height} in 0.0..=1.0) for action='crop_box'.",
                        "properties": {
                            "x": { "type": "number", "minimum": 0.0, "maximum": 0.95 },
                            "y": { "type": "number", "minimum": 0.0, "maximum": 0.95 },
                            "width": { "type": "number", "minimum": 0.05, "maximum": 1.0 },
                            "height": { "type": "number", "minimum": 0.05, "maximum": 1.0 }
                        },
                        "required": ["x", "y", "width", "height"]
                    },
                    "caseSensitive": { "type": "boolean", "default": false, "description": "Case-sensitive matching for action='search'." },
                    "reverseEven": { "type": "boolean", "default": false, "description": "Reverse the even PDF pages when interleaving a duplex scan." },
                    "oddOutput": { "type": "string", "description": "Output PDF path for odd pages in action='split_odd_even'." },
                    "evenOutput": { "type": "string", "description": "Output PDF path for even pages in action='split_odd_even'." },
                    "copies": { "type": "integer", "minimum": 2, "maximum": 10, "default": 2, "description": "Number of copies for action='duplicate_pages'." },
                    "collate": { "type": "boolean", "default": true, "description": "Collate copies (1,2,1,2) vs uncollated (1,1,2,2) for action='duplicate_pages'." },
                    "pagesPerChunk": { "type": "integer", "minimum": 1, "default": 5, "description": "Number of pages per output PDF chunk for action='split_chunks'." },
                    "afterEvery": { "type": "integer", "minimum": 1, "default": 1, "description": "Insert a blank page after every N pages for action='insert_blanks'." },
                    "subtitle": { "type": "string", "description": "Optional cover page subtitle for action='add_cover'." },
                    "gapPx": { "type": "integer", "minimum": 0, "maximum": 200, "default": 16, "description": "Vertical gap in pixels between pages for action='to_long_image'." },
                    "bookmarks": {
                        "type": "array",
                        "description": "Ordered Table of Contents bookmarks ({page, title, level?}) for action='set_bookmarks'.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "page": { "type": "integer", "minimum": 1 },
                                "title": { "type": "string" },
                                "level": { "type": "integer", "minimum": 0, "default": 0 }
                            },
                            "required": ["page", "title"]
                        }
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Pure-Rust PDF Operations",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_image_tools",
            "description": "Creative and developer image utilities: generate PWA/favicon icon packs, contact sheet grids, Before/After comparison collages, responsive srcset bundles, N×M grid slices, sprite sheets + CSS maps, dominant color palettes, perceptual dHash deduplication, QR codes, or Base64 Data URLs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": [
                            "icon_pack",
                            "contact_sheet",
                            "compare",
                            "srcset",
                            "slice",
                            "sprite_sheet",
                            "palette",
                            "dedupe",
                            "qr",
                            "qr_scan",
                            "qr_batch",
                            "qr_sheet",
                            "data_url",
                            "social_kit",
                            "make_gif",
                            "gif_frames",
                            "stitch",
                            "lqip",
                            "diff"
                        ]
                    },
                    "input": { "type": "string" },
                    "inputs": { "type": "array", "items": { "type": "string" } },
                    "output": { "type": "string", "description": "Output file or directory path depending on action." },
                    "format": { "type": "string", "default": "png" },
                    "quality": { "type": "integer", "minimum": 1, "maximum": 100, "default": 82 },
                    "cols": { "type": "integer", "minimum": 0, "default": 3 },
                    "rows": { "type": "integer", "minimum": 1, "default": 1 },
                    "cellSize": { "type": "integer", "minimum": 32, "default": 400 },
                    "gapPx": { "type": "integer", "minimum": 0, "default": 12 },
                    "vertical": { "type": "boolean", "default": false },
                    "leftLabel": { "type": "string" },
                    "rightLabel": { "type": "string" },
                    "count": { "type": "integer", "minimum": 1, "maximum": 16, "default": 6 },
                    "threshold": { "type": "integer", "minimum": 0, "maximum": 32, "default": 5 },
                    "content": { "type": "string", "description": "Text or URL for QR code generation." },
                    "darkHex": { "type": "string", "default": "#000000" },
                    "lightHex": { "type": "string", "default": "#ffffff" },
                    "gradientHex": { "type": "string", "description": "Optional diagonal gradient end hex color for styled QR codes." },
                    "eyeHex": { "type": "string", "description": "Optional corner finder eye accent hex color for styled QR codes." },
                    "transparentBg": { "type": "boolean", "default": false, "description": "Transparent background for styled QR codes." },
                    "qrStyle": { "type": "string", "enum": ["square", "rounded", "dots", "diamond"], "default": "square", "description": "Module dot shape for styled QR codes." },
                    "qrEyeStyle": { "type": "string", "enum": ["square", "rounded", "circle"], "default": "square", "description": "Corner finder eye style for styled QR codes." },
                    "qrEcLevel": { "type": "string", "enum": ["low", "medium", "quartile", "high"], "default": "medium", "description": "QR error correction level (auto-upgrades to high when logoPath is set)." },
                    "logoPath": { "type": "string", "description": "Optional center brand logo image path (PNG/JPG/WebP/SVG) for styled QR codes." },
                    "logoScalePercent": { "type": "number", "minimum": 10, "maximum": 28, "default": 20, "description": "Center logo scale as % of QR width." },
                    "frameLabel": { "type": "string", "description": "Optional Scan-Me CTA frame label beneath the QR code." },
                    "entries": {
                        "type": "array",
                        "description": "Array of {label, content} pairs for action='qr_batch'.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "label": { "type": "string" },
                                "content": { "type": "string" }
                            },
                            "required": ["content"]
                        }
                    },
                    "sizePx": { "type": "integer", "minimum": 16, "maximum": 4096, "default": 1024 },
                    "delayMs": { "type": "integer", "minimum": 20, "maximum": 10000, "default": 300, "description": "Frame delay in milliseconds for make_gif." },
                    "maxWidth": { "type": "integer", "minimum": 16, "description": "Optional max width for make_gif." },
                    "direction": { "type": "string", "enum": ["vertical", "horizontal"], "default": "vertical", "description": "Stitch direction for action='stitch'." },
                    "padding": { "type": "integer", "minimum": 0, "default": 0, "description": "Gap in pixels between stitched images." },
                    "showLabels": { "type": "boolean", "default": false, "description": "Render filename captions beneath each tile for action='contact_sheet'." }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Image Dev & Creative Utilities",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_media_tools",
            "description": "FFmpeg-powered video and audio utilities: merge videos, merge audio tracks, generate 3×3 video storyboards, extract frame sequences at target FPS, render audio waveform PNGs, build image-to-video slideshows, create Cover+Audio audiogram MP4s, or split media losslessly into equal-duration chunks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": [
                            "merge_videos",
                            "merge_audio",
                            "storyboard",
                            "extract_frames",
                            "waveform",
                            "slideshow",
                            "audiogram",
                            "split_segments",
                            "poster",
                            "convert_subtitles",
                            "script_to_subtitles",
                            "compare_videos",
                            "pip_video",
                            "video_grid",
                            "xfade_videos",
                            "title_card",
                            "preview_frame_fx"
                        ]
                    },
                    "input": { "type": "string" },
                    "inputs": { "type": "array", "items": { "type": "string" } },
                    "title": { "type": "string", "description": "Main title text for action='title_card'." },
                    "subtitle": { "type": "string", "description": "Optional subtitle text for action='title_card'." },
                    "bgHex": { "type": "string", "default": "#0f172a", "description": "Background hex color for action='title_card'." },
                    "accentHex": { "type": "string", "default": "#6366f1", "description": "Accent bar hex color for action='title_card'." },
                    "transition": { "type": "string", "default": "fade", "description": "Transition style for action='xfade_videos' (fade, dissolve, wipeleft, wiperight, slideleft, circleopen, smoothleft)." },
                    "durationSecs": { "type": "number", "minimum": 0.15, "maximum": 3.0, "default": 0.75, "description": "Transition duration in seconds for action='xfade_videos'." },
                    "tileWidth": { "type": "integer", "minimum": 160, "maximum": 1920, "default": 640, "description": "Per-tile width in pixels for action='video_grid'." },
                    "tileHeight": { "type": "integer", "minimum": 120, "maximum": 1080, "default": 360, "description": "Per-tile height in pixels for action='video_grid'." },
                    "vertical": { "type": "boolean", "default": false, "description": "Stack top-and-bottom instead of side-by-side for action='compare_videos'." },
                    "position": { "type": "string", "enum": ["top_left", "top_center", "top_right", "middle_left", "center", "middle_right", "bottom_left", "bottom_center", "bottom_right"], "default": "bottom_right", "description": "Corner anchor for action='pip_video'." },
                    "scalePercent": { "type": "number", "minimum": 10.0, "maximum": 50.0, "default": 28.0, "description": "Overlay width % for action='pip_video'." },
                    "marginPx": { "type": "integer", "minimum": 0, "default": 24, "description": "Corner edge margin in pixels for action='pip_video'." },
                    "cover": { "type": "string", "description": "Cover image path for audiogram." },
                    "audio": { "type": "string", "description": "Optional soundtrack path for slideshow." },
                    "output": { "type": "string", "description": "Output file or directory path." },
                    "offsetSecs": { "type": "number", "default": 0.0, "description": "Timing shift in seconds for action='convert_subtitles'." },
                    "text": { "type": "string", "description": "Plain-text voiceover script for action='script_to_subtitles'." },
                    "maxChars": { "type": "integer", "minimum": 14, "maximum": 60, "default": 32, "description": "Max characters per subtitle line for action='script_to_subtitles'." },
                    "fps": { "type": "number", "minimum": 0.1, "maximum": 60.0, "default": 1.0 },
                    "format": { "type": "string", "default": "png" },
                    "frames": { "type": "integer", "minimum": 1, "maximum": 36, "default": 9 },
                    "cols": { "type": "integer", "minimum": 1, "maximum": 6, "default": 3 },
                    "seconds": { "type": "number", "minimum": 0.5, "default": 3.0 },
                    "width": { "type": "integer", "minimum": 160, "default": 1280 },
                    "height": { "type": "integer", "minimum": 80, "default": 720 },
                    "colorHex": { "type": "string", "default": "#6366f1" },
                    "bgHex": { "type": "string", "default": "#18181b" },
                    "videoFilter": { "type": "string", "enum": ["none", "cinematic", "vintage", "vivid", "warm", "cool", "bw_tonal", "super8"], "default": "none" },
                    "videoBrightness": { "type": "number", "minimum": -1.0, "maximum": 1.0, "default": 0.0 },
                    "videoContrast": { "type": "number", "minimum": 0.2, "maximum": 2.0, "default": 1.0 },
                    "videoSaturation": { "type": "number", "minimum": 0.0, "maximum": 3.0, "default": 1.0 },
                    "videoNoir": { "type": "boolean", "default": false },
                    "cinemaBars": { "type": "boolean", "default": false }
                },
                "required": ["action", "output"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Video & Audio Media Utilities",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_pipeline",
            "description": "Execute a multi-step dependent media pipeline in a single call with zero intermediate LLM round-trips. Reference previous step outputs using '$prev' or '$step.0', '$step.1', etc. inside 'input' or 'inputs'.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "tool": {
                                    "type": "string",
                                    "enum": ["wandel_convert", "wandel_pdf_ops", "wandel_image_tools", "wandel_media_tools", "wandel_audio_tags", "wandel_image_meta", "wandel_video_meta", "wandel_video_editor", "wandel_tts"]
                                },
                                "arguments": { "type": "object" }
                            },
                            "required": ["tool", "arguments"]
                        }
                    }
                },
                "required": ["steps"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Multi-Step Composable Media Pipeline",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_audio_tags",
            "description": "Lossless single & bulk audio metadata tagger (Kid3-inspired, pure-Rust lofty, zero re-encoding) for MP3, FLAC, M4A/MP4, OGG, Opus, WAV, and AIFF. Supports reading tags, tri-state bulk writing, cover art embedding/extraction, sequential track auto-numbering, Tag-from-Filename parsing, Rename-from-Tags, and stripping all tags.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["read", "write", "from_filename", "rename_from_tags", "extract_cover", "strip", "export_csv", "import_csv"]
                    },
                    "input": { "type": "string", "description": "Single audio file path." },
                    "inputs": { "type": "array", "items": { "type": "string" }, "description": "Ordered audio file paths for bulk tagging/auto-numbering." },
                    "output": { "type": "string", "description": "Output image path for action='extract_cover'." },
                    "pattern": { "type": "string", "description": "Template pattern for from_filename (e.g. '{track} - {artist} - {title}') or rename_from_tags (e.g. '{track:02} - {title}')." },
                    "dryRun": { "type": "boolean", "default": false, "description": "Preview changes without modifying files on disk." },
                    "title": { "type": ["string", "null"] },
                    "artist": { "type": ["string", "null"] },
                    "album": { "type": ["string", "null"] },
                    "albumArtist": { "type": ["string", "null"] },
                    "year": { "type": ["integer", "null"] },
                    "trackNumber": { "type": ["integer", "null"] },
                    "trackTotal": { "type": ["integer", "null"] },
                    "discNumber": { "type": ["integer", "null"] },
                    "discTotal": { "type": ["integer", "null"] },
                    "genre": { "type": ["string", "null"] },
                    "composer": { "type": ["string", "null"] },
                    "comment": { "type": ["string", "null"] },
                    "bpm": { "type": ["integer", "null"] },
                    "lyrics": { "type": ["string", "null"] },
                    "coverPath": { "type": "string", "description": "Image file path to embed as front album cover art." },
                    "clearCover": { "type": "boolean", "default": false },
                    "autoNumber": { "type": "boolean", "default": false, "description": "Sequentially auto-number tracks 1..N across inputs." },
                    "startAt": { "type": "integer", "minimum": 1, "default": 1 },
                    "textTransform": { "type": "string", "enum": ["none", "title_case", "uppercase", "lowercase", "trim", "underscores_to_spaces"], "default": "none" }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Lossless Single & Bulk Audio Tag Editor",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_image_meta",
            "description": "Lossless single & bulk image metadata & IPTC AI provenance tag editor (pure-Rust, zero pixel re-encoding) for JPEG, PNG, and WebP. Supports reading XMP/EXIF/GPS/AI tags, tri-state bulk writing (title, description, creator, copyright, credit, keywords, rating, software, dateCreated, city, country, webStatement, digitalSourceType, aiGenerator, aiModel, aiPrompt, aiSeed, allowAiTraining), GPS-only strip, full metadata strip, and CSV export/import.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["read", "write", "strip_gps", "strip_all", "export_csv", "import_csv", "auto_detect_ai", "rename_from_meta"]
                    },
                    "input": { "type": "string", "description": "Single image file path (or CSV path for action='import_csv')." },
                    "inputs": { "type": "array", "items": { "type": "string" }, "description": "Ordered image file paths for bulk reading, writing, stripping, or CSV export." },
                    "output": { "type": "string", "description": "Output CSV file path for action='export_csv'." },
                    "pattern": { "type": "string", "description": "Filename rename template for action='rename_from_meta' (e.g. '{date}_{creator}_{title}')." },
                    "dryRun": { "type": "boolean", "default": false, "description": "Preview renames without modifying files on disk." },
                    "title": { "type": ["string", "null"] },
                    "description": { "type": ["string", "null"] },
                    "creator": { "type": ["string", "null"] },
                    "copyright": { "type": ["string", "null"] },
                    "credit": { "type": ["string", "null"] },
                    "keywords": { "type": ["array", "null"], "items": { "type": "string" } },
                    "rating": { "type": ["integer", "null"], "minimum": 0, "maximum": 5 },
                    "software": { "type": ["string", "null"] },
                    "dateCreated": { "type": ["string", "null"] },
                    "city": { "type": ["string", "null"] },
                    "country": { "type": ["string", "null"] },
                    "webStatement": { "type": ["string", "null"] },
                    "digitalSourceType": {
                        "type": ["string", "null"],
                        "enum": ["unspecified", "digital_capture", "trained_algorithmic_media", "composite_with_trained_algorithmic_media", "algorithmic_media", "digital_art", null]
                    },
                    "aiGenerator": { "type": ["string", "null"] },
                    "aiModel": { "type": ["string", "null"] },
                    "aiPrompt": { "type": ["string", "null"] },
                    "aiSeed": { "type": ["string", "null"] },
                    "allowAiTraining": { "type": ["boolean", "null"] },
                    "stripExifGps": { "type": "boolean", "default": false }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Lossless Image Metadata & AI Provenance Editor",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_video_meta",
            "description": "Lossless single & bulk video metadata, AI provenance & YouTube chapter marker editor (FFmpeg -c copy, zero re-encoding) for MP4, MOV, MKV, and WebM. Supports reading tags/chapters, tri-state bulk writing, YouTube timestamp chapter parsing/embedding, stripping all metadata, and CSV export/import.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["read", "write", "set_chapters", "strip_all", "export_csv", "import_csv"]
                    },
                    "input": { "type": "string", "description": "Single video file path (or CSV path for action='import_csv')." },
                    "inputs": { "type": "array", "items": { "type": "string" }, "description": "Ordered video file paths for bulk operations." },
                    "output": { "type": "string", "description": "Output CSV file path for action='export_csv'." },
                    "title": { "type": ["string", "null"] },
                    "artist": { "type": ["string", "null"] },
                    "album": { "type": ["string", "null"] },
                    "date": { "type": ["string", "null"] },
                    "genre": { "type": ["string", "null"] },
                    "comment": { "type": ["string", "null"] },
                    "description": { "type": ["string", "null"] },
                    "copyright": { "type": ["string", "null"] },
                    "digitalSourceType": {
                        "type": ["string", "null"],
                        "enum": ["unspecified", "digital_capture", "trained_algorithmic_media", "composite_with_trained_algorithmic_media", "algorithmic_media", "digital_art", null]
                    },
                    "aiGenerator": { "type": ["string", "null"] },
                    "aiModel": { "type": ["string", "null"] },
                    "aiPrompt": { "type": ["string", "null"] },
                    "chaptersText": { "type": "string", "description": "YouTube-style chapter lines (e.g. '00:00 Intro\\n01:25 Demo') for action='set_chapters' or 'write'." },
                    "chapters": {
                        "type": ["array", "null"],
                        "items": {
                            "type": "object",
                            "properties": {
                                "startSecs": { "type": "number" },
                                "endSecs": { "type": "number" },
                                "title": { "type": "string" }
                            },
                            "required": ["startSecs", "endSecs", "title"]
                        }
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Lossless Video Metadata & Chapters Editor",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_video_editor",
            "description": "High-performance multi-track video editor & vast transition engine (46 native FFmpeg xfade transitions including Top 10 World-Class shelf, per-clip trim/crop/speed/color/Ken Burns, independent extracted/music audio tracks, timed text overlays, and GPU hardware-accelerated rendering).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list_transitions", "render_project", "extract_clip_audio"]
                    },
                    "input": { "type": "string", "description": "Source video path for action='extract_clip_audio'." },
                    "output": { "type": "string", "description": "Output video (.mp4) or extracted audio (.m4a) path." },
                    "project": {
                        "type": "object",
                        "description": "Complete TimelineProject JSON ({width, height, fps, codec, quality, useHardwareAccel, clips, transitions, audioTracks, overlays}) for action='render_project'."
                    }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Multi-Track Video Editor & Transition Studio",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        },
        {
            "name": "wandel_tts",
            "description": "Offline Text-to-Speech (TTS) & Unified On-Demand AI Model Manager (Native OS voices, on-demand Neural Piper voices & Local GGUF LLMs hosted on wandel.meghrazchi.com, PDF-to-Audiobook, synced .srt subtitle generation, and offline Whisper auto transcript of video/audio with action='transcribe').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["list_voices", "list_models", "download_model", "delete_model", "synthesize", "pdf_to_audiobook", "transcribe"]
                    },
                    "category": { "type": "string", "enum": ["tts", "stt", "llm"], "description": "Optional model category filter for list_models." },
                    "refreshRemote": { "type": "boolean", "description": "Refresh catalog from model source manifest.json." },
                    "baseUrl": { "type": "string", "description": "Optional custom model mirror base URL (default: https://wandel.meghrazchi.com)." },
                    "modelId": { "type": "string", "description": "AI model ID for download_model or delete_model, or the Whisper model for transcribe (whisper-tiny, whisper-base, whisper-small; default: best installed)." },
                    "text": { "type": "string", "description": "Text to synthesize for action='synthesize'." },
                    "input": { "type": "string", "description": "Source PDF path for action='pdf_to_audiobook', or video/audio path for action='transcribe'." },
                    "output": { "type": "string", "description": "Output audio path (.mp3, .wav, .m4a, .flac, .ogg). Optional transcript file (.srt, .vtt, .txt) for action='transcribe'." },
                    "language": { "type": "string", "description": "Spoken language code for transcribe, e.g. en or de (default: auto-detect)." },
                    "translateToEnglish": { "type": "boolean", "description": "Translate the transcript to English." },
                    "timestamps": { "type": "boolean", "description": "Add timestamps to a .txt transcript." },
                    "engine": { "type": "string", "enum": ["auto", "system", "piper", "kokoro"] },
                    "voiceId": { "type": "string" },
                    "speed": { "type": "number", "description": "Speaking speed multiplier (0.5..2.0)." },
                    "pitchSemitones": { "type": "number", "description": "Pitch shift in semitones (-12..12)." },
                    "normalizeLufs": { "type": "boolean" },
                    "generateSrt": { "type": "boolean" }
                },
                "required": ["action"],
                "additionalProperties": false
            },
            "annotations": {
                "title": "Offline Text-to-Speech & On-Demand AI Models",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        }
    ])
}

pub fn resource_definitions() -> Value {
    json!([
        {
            "uri": "wandel://capabilities",
            "name": "Wandel Capabilities & Hardware",
            "description": "Detected CPU cores, GPU hardware encoders, FFmpeg status, supported formats, and built-in presets.",
            "mimeType": "application/json"
        }
    ])
}

pub fn prompt_definitions() -> Value {
    json!([
        {
            "name": "optimize-for-web",
            "description": "Optimize a folder of images into lightweight WebP/AVIF assets and responsive srcset bundles.",
            "arguments": [
                { "name": "path", "description": "File or folder path to optimize", "required": true }
            ]
        },
        {
            "name": "prepare-social-video",
            "description": "Reframe a landscape video to 9:16 with a softly blurred background and denoised audio.",
            "arguments": [
                { "name": "path", "description": "Input video file path", "required": true }
            ]
        },
        {
            "name": "clean-pdf-for-sharing",
            "description": "Scrub identifying metadata, add page numbers, and optionally compress a PDF before external sharing.",
            "arguments": [
                { "name": "path", "description": "Input PDF path", "required": true }
            ]
        }
    ])
}

pub fn get_prompt(name: &str, args: &Value) -> Option<Value> {
    let path = args
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("<path>");
    match name {
        "optimize-for-web" => Some(json!({
            "description": "Optimize media assets for fast web delivery using Wandel.",
            "messages": [{
                "role": "user",
                "content": {
                    "type": "text",
                    "text": format!(
                        "Inspect '{}' with wandel_inspect, then batch-convert images in parallel using wandel_convert with preset='web', to='webp', quality=82, maxWidth=1920, and summarize total bytes saved.",
                        path
                    )
                }
            }]
        })),
        "prepare-social-video" => Some(json!({
            "description": "Convert a landscape clip into a 9:16 vertical social video with blurred background.",
            "messages": [{
                "role": "user",
                "content": {
                    "type": "text",
                    "text": format!(
                        "Convert '{}' using wandel_convert with to='mp4', videoReframe='9:16', denoiseAudio=true, and report the output path and size.",
                        path
                    )
                }
            }]
        })),
        "clean-pdf-for-sharing" => Some(json!({
            "description": "Strip metadata and add page numbers to a PDF.",
            "messages": [{
                "role": "user",
                "content": {
                    "type": "text",
                    "text": format!(
                        "Use wandel_pdf_ops with action='scrub_metadata' on '{}', then add page numbers with action='number' and text='Page {{n}} of {{total}}'.",
                        path
                    )
                }
            }]
        })),
        _ => None,
    }
}
