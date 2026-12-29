export type MediaKind = "image" | "video" | "audio" | "pdf";

export type ImageFormat =
  | "png"
  | "jpg"
  | "webp"
  | "avif"
  | "gif"
  | "bmp"
  | "tiff"
  | "ico"
  | "heic"
  | "jxl"
  | "svg";

export type VideoFormat =
  | "mp4_h264"
  | "mp4_h265"
  | "webm_vp9"
  | "webm_av1"
  | "mov"
  | "mkv"
  | "avi"
  | "gif"
  | "animated_webp";

export type AspectCrop =
  | "square1x1"
  | "landscape16x9"
  | "portrait9x16"
  | "standard4x3"
  | "photo3x2";

export type AudioFormat = "mp3" | "wav" | "aac" | "flac" | "opus";

export type VideoTarget =
  | { kind: "video"; format: VideoFormat }
  | { kind: "audio"; format: AudioFormat };

export type ResizeMode =
  | { mode: "original" }
  | { mode: "max_dimensions"; width: number | null; height: number | null }
  | { mode: "exact"; width: number; height: number; keep_aspect_ratio: boolean }
  | { mode: "percentage"; percent: number };

export type FrameGradient =
  | "none"
  | "indigo"
  | "sunset"
  | "ocean"
  | "emerald"
  | "midnight";

export type ImageFilterPreset =
  | "none"
  | "clarendon"
  | "juno"
  | "valencia"
  | "gingham"
  | "lark"
  | "ludwig"
  | "lofi"
  | "xpro2"
  | "sierra"
  | "aden"
  | "g6_brew"
  | "smooth_retouch"
  | "cozy"
  | "super8"
  | "s5_tonal"
  | "manga"
  | "time_warp"
  | "sepia"
  | "warm"
  | "cool"
  | "vintage"
  | "high_contrast_bw"
  | "invert";

export interface FilterCatalogEntry {
  id: ImageFilterPreset;
  name: string;
  category: "classic" | "film" | "creative" | "basic";
  description: string;
}

export const FILTER_CATALOG: FilterCatalogEntry[] = [
  { id: "none", name: "Original", category: "basic", description: "No filter applied." },
  { id: "clarendon", name: "Clarendon", category: "classic", description: "Cool shadows with boosted contrast and saturation that keep skin tones natural." },
  { id: "juno", name: "Juno", category: "classic", description: "Brightens highlights and intensifies warm reds, oranges, and yellows." },
  { id: "valencia", name: "Valencia", category: "classic", description: "Warm nostalgic yellow-amber tint with a gentle exposure lift." },
  { id: "gingham", name: "Gingham", category: "classic", description: "Softens colors with a hazy, lifted-black vintage fade." },
  { id: "lark", name: "Lark", category: "classic", description: "Brightens and cools photos while enhancing blues and greens for landscapes." },
  { id: "ludwig", name: "Ludwig", category: "classic", description: "Brings out warm red tones while subtly muting cool hues for clean polish." },
  { id: "lofi", name: "Lo-Fi", category: "classic", description: "Cranks saturation and deepens shadows for bold, dramatic punch." },
  { id: "xpro2", name: "X-Pro II", category: "classic", description: "High contrast, warm golden highlights, cool shadows, and a bold dark vignette." },
  { id: "sierra", name: "Sierra", category: "classic", description: "Soft dreamy glow with muted contrast and a subtle vignette." },
  { id: "aden", name: "Aden", category: "classic", description: "Pastel desaturated tones that soften harsh lighting and flatter skin." },
  { id: "g6_brew", name: "G6 (Brew)", category: "film", description: "Warm retro film color grade with amber highlights and faded cool shadows." },
  { id: "smooth_retouch", name: "Smooth Retouch", category: "film", description: "Edge-preserving beauty pass that softens skin texture and balances indoor light." },
  { id: "cozy", name: "Cozy", category: "film", description: "Gentle portrait warmth and soft contrast for talking-head shots and vlogs." },
  { id: "super8", name: "Super 8 Film", category: "film", description: "Warm retro film grading with procedural grain and a subtle corner light leak." },
  { id: "s5_tonal", name: "S5 / Tonal", category: "film", description: "Crisp high-contrast monochrome black-and-white for dramatic editorial looks." },
  { id: "manga", name: "Manga Cel", category: "creative", description: "Pure-Rust Sobel ink outlines with cel-shaded color quantization." },
  { id: "time_warp", name: "Time Warp", category: "creative", description: "Wave-freeze optical distortion with the signature glowing cyan scan line." },
  { id: "sepia", name: "Sepia", category: "basic", description: "Classic warm monochrome sepia tone." },
  { id: "warm", name: "Warm", category: "basic", description: "Subtle golden warmth boost." },
  { id: "cool", name: "Cool", category: "basic", description: "Crisp cool blue tint." },
  { id: "vintage", name: "Vintage", category: "basic", description: "Warm faded retro color balance." },
  { id: "high_contrast_bw", name: "B&W+", category: "basic", description: "High-contrast black and white." },
  { id: "invert", name: "Invert", category: "basic", description: "Negative RGB color inversion." },
];

export type VideoPlaybackMode = "normal" | "reverse" | "boomerang";

export type VideoAspectReframe =
  | "none"
  | "portrait9x16"
  | "portrait4x5"
  | "square1x1"
  | "landscape16x9";

export interface ResponsiveSetResult {
  files: string[];
  htmlSnippet: string;
}

export interface SpriteSheetResult {
  imagePath: string;
  cssPath: string;
  cssSnippet: string;
  width: number;
  height: number;
  count: number;
}

export type WatermarkPosition =
  | "top_left"
  | "top_center"
  | "top_right"
  | "middle_left"
  | "center"
  | "middle_right"
  | "bottom_left"
  | "bottom_center"
  | "bottom_right"
  | "custom";

export interface WatermarkSettings {
  imagePath: string;
  opacity: number;
  scalePercent: number;
  marginPx: number;
  position: WatermarkPosition;
  customX?: number | null;
  customY?: number | null;
}

export type PdfPageFit = "fit_to_image" | "a4" | "letter";

export interface TextWatermarkSettings {
  text: string;
  fontSizePercent: number;
  color: string;
  opacity: number;
  marginPx: number;
  position: WatermarkPosition;
  tiled?: boolean;
  customX?: number | null;
  customY?: number | null;
}

export interface PdfSettings {
  dpi: number;
  pageRange: string;
}

export interface NormalizedCrop {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface DuplicateGroup {
  keeper: string;
  duplicates: string[];
}

export type FrameStyle =
  | "plain"
  | "browser_light"
  | "browser_dark"
  | "polaroid"
  | "film_strip";

export interface LowerThirdSettings {
  title: string;
  subtitle?: string | null;
  accentHex: string;
  startSecs: number;
  durationSecs: number;
}

export type AudioEqPreset =
  | "none"
  | "podcast"
  | "bass_boost"
  | "treble_boost"
  | "telephone";

export type VideoColorFilter =
  | "none"
  | "cinematic"
  | "vintage"
  | "vivid"
  | "warm"
  | "cool"
  | "bw_tonal"
  | "super8";

export interface ImageSettings {
  format: ImageFormat;
  quality: number;
  lossless: boolean;
  resize: ResizeMode;
  neverUpscale: boolean;
  stripMetadata: boolean;
  targetSizeKb: number | null;
  rotate: number;
  flipHorizontal: boolean;
  flipVertical: boolean;
  cropAspect: AspectCrop | null;
  customCrop: NormalizedCrop | null;
  padAspect: AspectCrop | null;
  padBlur?: boolean;
  autoTrimBorder: boolean;
  autoTrimTolerance: number;
  cornerRadiusPercent: number;
  framePaddingPx: number;
  frameGradient: FrameGradient;
  frameStyle?: FrameStyle;
  dropShadow: boolean;
  grayscale: boolean;
  sharpen: boolean;
  autoLevels: boolean;
  filterPreset: ImageFilterPreset;
  filterIntensity?: number;
  lutPath?: string | null;
  blurSigma: number;
  pixelateBlock: number;
  vignetteStrength: number;
  brightness: number;
  contrast: number;
  saturation: number;
  temperature?: number;
  tint?: number;
  exposure?: number;
  shadows?: number;
  highlights?: number;
  clarity?: number;
  grainStrength?: number;
  hueShift?: number;
  splitTone?: [string, string, number] | null;
  halationStrength?: number;
  chromaticAberrationPx?: number;
  dehaze?: number;
  borderPx?: number;
  borderHex?: string | null;
  fineRotateDeg?: number;
  tiltShift?: number;
  colorSplashHue?: number | null;
  colorSplashTolerance?: number;
  posterizeLevels?: number;
  ortonGlow?: number;
  sketchStrength?: number;
  halftoneDotPx?: number;
  radialBlur?: number;
  solarizeThreshold?: number;
  embossStrength?: number;
  oilPaintRadius?: number;
  thermalStrength?: number;
  ditherLevels?: number;
  cyanotypeStrength?: number;
  anaglyphPx?: number;
  neonEdges?: number;
  kaleidoscope?: boolean;
  stencilThreshold?: number;
  scanlines?: number;
  channelSwap?: ChannelSwapMode;
  autoWhiteBalance?: boolean;
  lightLeak?: number;
  qrOverlay?: QrOverlaySettings | null;
  lensDistortion?: number;
  reflectionPercent?: number;
  bloomStrength?: number;
  perspectiveTilt?: number;
  mistStrength?: number;
  detailEnhance?: number;
  backgroundHex: string | null;
  watermark: WatermarkSettings | null;
  textWatermark: TextWatermarkSettings | null;
  blurRegions?: NormalizedCrop[];
  removeBgColor?: string | null;
  removeBgTolerance?: number;
  replaceBgImage?: string | null;
  extraFormats?: ImageFormat[];
  captionText?: string | null;
  duotone?: [string, string] | null;
}

export type ChannelSwapMode = "none" | "rbg" | "grb" | "bgr" | "infrared";

export interface QrOverlaySettings {
  content: string;
  position: WatermarkPosition;
  scalePercent: number;
  marginPx: number;
  darkHex: string;
  lightHex: string;
  frameLabel?: string | null;
}

export interface PdfQrHit {
  page: number;
  content: string;
  kind: string;
}

export interface PdfDiffPage {
  page: number;
  changedPixels: number;
  totalPixels: number;
  diffPercent: number;
}

export interface PdfDiffResult {
  pages: PdfDiffPage[];
  changedPages: number;
  maxDiffPercent: number;
  outputBytes: number;
}

export type DigitalSourceType =
  | "unspecified"
  | "digital_capture"
  | "trained_algorithmic_media"
  | "composite_with_trained_algorithmic_media"
  | "algorithmic_media"
  | "digital_art";

export interface CustomMetadataTag {
  key: string;
  value: string;
}

export interface MediaBrandingSettings {
  embedWandelBranding: boolean;
  creatorName: string;
  copyright: string;
  credit: string;
  customTags: CustomMetadataTag[];
}

export const DEFAULT_BRANDING: MediaBrandingSettings = {
  embedWandelBranding: true,
  creatorName: "Wandel",
  copyright: "© Wandel",
  credit: "Created with Wandel",
  customTags: [],
};

export interface ImageMetaInfo {
  path: string;
  fileName: string;
  format: string;
  width: number;
  height: number;
  sizeBytes: number;
  hasExif: boolean;
  hasGps: boolean;
  hasXmp: boolean;
  title: string | null;
  description: string | null;
  creator: string | null;
  copyright: string | null;
  credit: string | null;
  keywords: string[];
  rating: number | null;
  software: string | null;
  dateCreated: string | null;
  city: string | null;
  country: string | null;
  webStatement: string | null;
  digitalSourceType: DigitalSourceType;
  aiGenerator: string | null;
  aiModel: string | null;
  aiPrompt: string | null;
  aiSeed: string | null;
  allowAiTraining: boolean | null;
  customTags?: CustomMetadataTag[];
}

export interface ImageMetaPatch {
  title: FieldPatch<string>;
  description: FieldPatch<string>;
  creator: FieldPatch<string>;
  copyright: FieldPatch<string>;
  credit: FieldPatch<string>;
  keywords: FieldPatch<string[]>;
  rating: FieldPatch<number>;
  software: FieldPatch<string>;
  dateCreated: FieldPatch<string>;
  city: FieldPatch<string>;
  country: FieldPatch<string>;
  webStatement: FieldPatch<string>;
  digitalSourceType: FieldPatch<DigitalSourceType>;
  aiGenerator: FieldPatch<string>;
  aiModel: FieldPatch<string>;
  aiPrompt: FieldPatch<string>;
  aiSeed: FieldPatch<string>;
  allowAiTraining: FieldPatch<boolean>;
  customTags?: FieldPatch<CustomMetadataTag[]>;
  stripExifGps: boolean;
}

export interface BatchMetaWriteResult {
  updated: number;
  failed: [string, string][];
}

export interface ImageRenamePreview {
  path: string;
  oldName: string;
  newName: string;
  changed: boolean;
}

export interface VideoChapter {
  startSecs: number;
  endSecs: number;
  title: string;
}

export interface VideoMetaInfo {
  path: string;
  fileName: string;
  format: string;
  durationSecs: number;
  width: number;
  height: number;
  sizeBytes: number;
  title: string | null;
  artist: string | null;
  album: string | null;
  date: string | null;
  genre: string | null;
  comment: string | null;
  description: string | null;
  copyright: string | null;
  encoder: string | null;
  digitalSourceType: DigitalSourceType;
  aiGenerator: string | null;
  aiModel: string | null;
  aiPrompt: string | null;
  chapters: VideoChapter[];
  customTags?: CustomMetadataTag[];
}

export interface VideoMetaPatch {
  title: FieldPatch<string>;
  artist: FieldPatch<string>;
  album: FieldPatch<string>;
  date: FieldPatch<string>;
  genre: FieldPatch<string>;
  comment: FieldPatch<string>;
  description: FieldPatch<string>;
  copyright: FieldPatch<string>;
  digitalSourceType: FieldPatch<DigitalSourceType>;
  aiGenerator: FieldPatch<string>;
  aiModel: FieldPatch<string>;
  aiPrompt: FieldPatch<string>;
  chapters: FieldPatch<VideoChapter[]>;
  customTags?: FieldPatch<CustomMetadataTag[]>;
}

export interface BatchVideoMetaResult {
  updated: number;
  failed: [string, string][];
}

export interface PdfBookmark {
  level: number;
  title: string;
  page: number;
}

export type ClipKind = "video" | "image" | "title_card";
export type KenBurnsPreset = "none" | "zoom_in" | "zoom_out" | "pan_left" | "pan_right";
export type ExportCodec = "h264" | "h265";
export type ExportQuality = "fast_gpu" | "high" | "master";

export interface TransitionInfo {
  id: string;
  label: string;
  category: string;
  top10: boolean;
  description: string;
}

export interface TimelineClip {
  id: string;
  kind: ClipKind;
  path: string;
  inSecs: number;
  outSecs: number;
  durationSecs: number;
  speed: number;
  volume: number;
  muted: boolean;
  crop: NormalizedCrop | null;
  rotate: number;
  flipH: boolean;
  flipV: boolean;
  colorFilter: VideoColorFilter;
  reverse?: boolean;
  brightness: number;
  contrast: number;
  saturation: number;
  vignette: boolean;
  kenBurns: KenBurnsPreset;
  kenBurnsStart?: NormalizedCrop | null;
  kenBurnsEnd?: NormalizedCrop | null;
  titleText?: string | null;
  subtitleText?: string | null;
  bgHex?: string | null;
  accentHex?: string | null;
  /** UI-only helper metadata */
  fileName?: string;
  sourceDurationSecs?: number;
  filmstripUrl?: string | null;
}

export interface TimelineTransition {
  kind: string;
  durationSecs: number;
}

export interface TimelineAudioTrack {
  id: string;
  path: string;
  label: string;
  startAtSecs: number;
  trimInSecs: number;
  trimOutSecs: number;
  volume: number;
  fadeInSecs: number;
  fadeOutSecs: number;
  duckUnderVideo?: boolean;
  muted?: boolean;
  eqBands?: [number, number, number, number, number];
  /** Explicit audio lane index (0 = Extracted Audio A1, 1+ = A2, A3...) */
  laneIndex?: number;
  sourceDurationSecs?: number;
  /** UI-only normalized waveform peak bars (0..1) */
  peaks?: number[];
  /** Optional clip ID this audio was detached from */
  linkedClipId?: string;
}

export interface DetachedAudioResult {
  path: string;
  durationSecs: number;
  peaks: number[];
}

export interface MediaBinAsset {
  id: string;
  kind: "video" | "image" | "audio";
  path: string;
  fileName: string;
  durationSecs?: number;
  sizeBytes?: number;
  thumbnailDataUrl?: string | null;
}

export type OverlayPosition = "bottom" | "top" | "center" | "lower_third";

export interface TimelineOverlay {
  id: string;
  text: string;
  startSecs: number;
  endSecs: number;
  position?: OverlayPosition;
  fontSize?: number;
  colorHex?: string;
  bgHex?: string;
  opacity?: number;
}

export interface TimelineMediaOverlay {
  id: string;
  kind: "image" | "video";
  path: string;
  startSecs: number;
  endSecs: number;
  x: number;
  y: number;
  scalePercent: number;
  opacity: number;
  muted: boolean;
  /** UI-only helper metadata */
  fileName?: string;
}

export interface TimelineProject {
  width: number;
  height: number;
  fps: number;
  codec: ExportCodec;
  quality: ExportQuality;
  useHardwareAccel: boolean;
  clips: TimelineClip[];
  transitions: TimelineTransition[];
  audioTracks: TimelineAudioTrack[];
  overlays: TimelineOverlay[];
  mediaOverlays?: TimelineMediaOverlay[];
  branding?: MediaBrandingSettings;
}

export interface TimelineRenderResult {
  outputPath: string;
  outputBytes: number;
  durationSecs: number;
  usedFastCopy: boolean;
  encoderUsed: string;
}

export interface TimelineProgressEvent {
  percent: number;
  stage: string;
}

export interface PdfLinkHit {
  page: number;
  url: string;
  source: string;
}

export interface AudioTagInfo {
  path: string;
  fileName: string;
  format: string;
  tagTypes: string[];
  durationSecs: number;
  bitrateKbps: number | null;
  sampleRateHz: number | null;
  channels: number | null;
  title: string | null;
  artist: string | null;
  album: string | null;
  albumArtist: string | null;
  year: number | null;
  trackNumber: number | null;
  trackTotal: number | null;
  discNumber: number | null;
  discTotal: number | null;
  genre: string | null;
  composer: string | null;
  comment: string | null;
  bpm: number | null;
  lyrics: string | null;
  copyright?: string | null;
  encodedBy?: string | null;
  customTags?: CustomMetadataTag[];
  hasCover: boolean;
  coverMime: string | null;
  coverBytes: number;
  coverDataUrl: string | null;
}

export type FieldPatch<T> =
  | { op: "keep" }
  | { op: "set"; value: T }
  | { op: "clear" };

export type CoverPatch =
  | { op: "keep" }
  | { op: "set_path"; value: string }
  | { op: "clear" };

export type TagTextTransform =
  | "none"
  | "title_case"
  | "uppercase"
  | "lowercase"
  | "trim"
  | "underscores_to_spaces";

export interface AudioTagPatch {
  title: FieldPatch<string>;
  artist: FieldPatch<string>;
  album: FieldPatch<string>;
  albumArtist: FieldPatch<string>;
  year: FieldPatch<number>;
  trackNumber: FieldPatch<number>;
  trackTotal: FieldPatch<number>;
  discNumber: FieldPatch<number>;
  discTotal: FieldPatch<number>;
  genre: FieldPatch<string>;
  composer: FieldPatch<string>;
  comment: FieldPatch<string>;
  bpm: FieldPatch<number>;
  lyrics: FieldPatch<string>;
  copyright?: FieldPatch<string>;
  encodedBy?: FieldPatch<string>;
  customTags?: FieldPatch<CustomMetadataTag[]>;
  cover: CoverPatch;
  textTransform: TagTextTransform;
}

export interface AutoNumberOptions {
  startAt: number;
  setTotal: boolean;
  discNumber?: number | null;
  discTotal?: number | null;
}

export interface BatchTagWriteResult {
  updated: number;
  failed: [string, string][];
}

export interface TagFromFilenamePreview {
  path: string;
  fileName: string;
  matched: boolean;
  title: string | null;
  artist: string | null;
  album: string | null;
  year: number | null;
  trackNumber: number | null;
  discNumber: number | null;
  genre: string | null;
}

export interface RenameFromTagsPreview {
  oldPath: string;
  oldName: string;
  newPath: string;
  newName: string;
  changed: boolean;
}

export type SubtitlePosition = "social_safe" | "bottom" | "center" | "top";

export type SubtitleStyle =
  | "viral_pill"
  | "bold_yellow"
  | "clean_outline"
  | "minimal";

export interface SubtitleCue {
  startSecs: number;
  endSecs: number;
  text: string;
}

export interface VideoSettings {
  target: VideoTarget;
  quality: number;
  useHardwareAccel: boolean;
  resize: ResizeMode;
  neverUpscale: boolean;
  gifFps: number;
  audioBitrateKbps: number;
  stripMetadata: boolean;
  targetSizeMb: number | null;
  trimStartSecs: number | null;
  trimEndSecs: number | null;
  muteAudio: boolean;
  maxFps: number | null;
  speed: number;
  rotate: number;
  flipHorizontal: boolean;
  normalizeLoudness: boolean;
  sampleRateHz: number | null;
  mono: boolean;
  subtitlePath: string | null;
  subtitlePosition?: SubtitlePosition;
  subtitleStyle?: SubtitleStyle;
  subtitleSizePercent?: number;
  subtitleOffsetSecs?: number;
  subtitleSoftMux?: boolean;
  replaceAudioPath: string | null;
  mixAudioVolume?: number | null;
  videoHueDeg?: number;
  videoMotionBlur?: boolean;
  audioChorus?: boolean;
  videoRgbShift?: number;
  videoNoir?: boolean;
  audioMuffle?: boolean;
  subtitleKaraoke?: boolean;
  subtitleAccentHex?: string;
  progressBarHex?: string | null;
  qrOverlay?: QrOverlaySettings | null;
  audioWaveHex?: string | null;
  lowerThird?: LowerThirdSettings | null;
  watermark: WatermarkSettings | null;
  textWatermark?: TextWatermarkSettings | null;
  watermarkStartSecs?: number | null;
  watermarkEndSecs?: number | null;
  fadeInSecs: number | null;
  fadeOutSecs: number | null;
  trimSilence: boolean;
  playbackMode: VideoPlaybackMode;
  aspectReframe: VideoAspectReframe;
  remuxOnly: boolean;
  denoiseAudio: boolean;
  deinterlace: boolean;
  videoSharpen: boolean;
  audioGainDb: number;
  colorFilter?: VideoColorFilter;
  lutPath?: string | null;
  stabilize?: boolean;
  reframeCrop?: boolean;
  videoFade?: boolean;
  autoCropBlack?: boolean;
  audioPitchSemitones?: number;
  videoVignette?: boolean;
  flipVertical?: boolean;
  audioEq?: AudioEqPreset;
  captionText?: string | null;
  brightness?: number;
  contrast?: number;
  saturation?: number;
  audioCompress?: boolean;
  videoGrayscale?: boolean;
  videoBlur?: number;
  loopCount?: number;
  videoGrain?: number;
  audioHighpass?: boolean;
  videoDenoise?: boolean;
  cinemaBars?: boolean;
  audioStereoWiden?: boolean;
  videoGamma?: number;
  videoDeflicker?: boolean;
  audioLimiter?: boolean;
  customCrop?: NormalizedCrop | null;
  videoTemperature?: number;
  videoPixelate?: number;
  audioReverb?: boolean;
  audioGate?: boolean;
  videoNegate?: boolean;
  videoEdgeDetect?: boolean;
}

export interface DataUrlExport {
  dataUrl: string;
  mime: string;
  bytes: number;
  width: number;
  height: number;
}

export interface ColorSwatch {
  hex: string;
  r: number;
  g: number;
  b: number;
  percent: number;
}

export interface ImagePreview {
  originalDataUrl: string;
  convertedDataUrl: string;
  originalBytes: number;
  estimatedBytes: number;
  originalWidth: number;
  originalHeight: number;
  outputWidth: number;
  outputHeight: number;
  lumaHistogram?: number[];
  rgbHistogram?: [number[], number[], number[]];
}

export interface CustomPreset {
  id: string;
  name: string;
  settings: ConversionSettings;
}

export interface OutputSettings {
  outputDir: string | null;
  suffix: string;
  renameTemplate: string;
  preserveFolderStructure: boolean;
  overwrite: boolean;
  trashOriginals: boolean;
  bundleZip: boolean;
}

export interface ConversionSettings {
  image: ImageSettings;
  video: VideoSettings;
  pdf: PdfSettings;
  output: OutputSettings;
  branding?: MediaBrandingSettings;
  maxCpuThreads: number | null;
  maxConcurrentVideos: number | null;
}

export type Preset = "web_optimized" | "high_quality" | "small_size";

export interface FileMetadata {
  id: string;
  path: string;
  fileName: string;
  sizeBytes: number;
  mediaKind: MediaKind;
  sourceFormat: string;
  width: number | null;
  height: number | null;
  durationSecs: number | null;
  thumbnailDataUrl: string | null;
  relativeDir: string | null;
  pageCount: number | null;
}

export interface HardwareCapabilities {
  ffmpegAvailable: boolean;
  ffprobeAvailable: boolean;
  h264HwEncoder: string | null;
  h265HwEncoder: string | null;
  av1HwEncoder: string | null;
  gpuBackendName: string | null;
  cpuCores: number;
}

export type ItemStatus =
  | "pending"
  | "converting"
  | "completed"
  | "failed"
  | "cancelled";

export interface QueueItem extends FileMetadata {
  status: ItemStatus;
  progress: number;
  outputPath?: string;
  outputBytes?: number;
  durationMs?: number;
  error?: string;
  overrideImageFormat?: ImageFormat;
  overrideVideoTarget?: VideoTarget;
}

export interface WatchFolderInfo {
  folderPath: string;
  convertedCount: number;
}

export interface WatchConvertedPayload {
  folderPath: string;
  fileName: string;
  outputPath: string;
  inputBytes: number;
  outputBytes: number;
}

export interface HistoryEntry {
  id: string;
  fileName: string;
  outputPath: string;
  inputBytes: number;
  outputBytes: number;
  timestamp: number;
  source: "manual" | "watch";
}

export interface LifetimeStats {
  totalFiles: number;
  totalInputBytes: number;
  totalOutputBytes: number;
}

export interface MetadataEntry {
  label: string;
  value: string;
}

export interface DetailedMetadata {
  fileName: string;
  path: string;
  mediaKind: MediaKind;
  sizeBytes: number;
  hasExif: boolean;
  hasGpsWarning: boolean;
  entries: MetadataEntry[];
}

export type Locale = "en" | "de";

export type ProgressEvent =
  | { event: "batchStarted"; data: { total: number } }
  | { event: "fileStarted"; data: { id: string; outputPath: string } }
  | { event: "fileProgress"; data: { id: string; percent: number } }
  | {
      event: "fileCompleted";
      data: {
        id: string;
        outputPath: string;
        outputBytes: number;
        durationMs: number;
      };
    }
  | { event: "fileFailed"; data: { id: string; error: string } }
  | { event: "fileCancelled"; data: { id: string } }
  | {
      event: "batchFinished";
      data: {
        completed: number;
        failed: number;
        cancelled: number;
        totalDurationMs: number;
      };
    };

export const IMAGE_OUTPUT_FORMATS: {
  value: ImageFormat;
  label: string;
  supportsQuality: boolean;
  supportsLossless: boolean;
}[] = [
  { value: "webp", label: "WebP", supportsQuality: true, supportsLossless: true },
  { value: "jpg", label: "JPG", supportsQuality: true, supportsLossless: false },
  { value: "png", label: "PNG", supportsQuality: false, supportsLossless: true },
  { value: "avif", label: "AVIF", supportsQuality: true, supportsLossless: false },
  { value: "jxl", label: "JPEG XL", supportsQuality: true, supportsLossless: true },
  { value: "heic", label: "HEIC", supportsQuality: true, supportsLossless: false },
  { value: "gif", label: "GIF", supportsQuality: false, supportsLossless: false },
  { value: "tiff", label: "TIFF", supportsQuality: false, supportsLossless: true },
  { value: "bmp", label: "BMP", supportsQuality: false, supportsLossless: true },
  { value: "ico", label: "ICO", supportsQuality: false, supportsLossless: false },
];

export const VIDEO_OUTPUT_FORMATS: { value: VideoFormat; label: string }[] = [
  { value: "mp4_h264", label: "MP4 (H.264)" },
  { value: "mp4_h265", label: "MP4 (H.265 / HEVC)" },
  { value: "webm_vp9", label: "WebM (VP9)" },
  { value: "webm_av1", label: "WebM (AV1)" },
  { value: "mov", label: "MOV" },
  { value: "mkv", label: "MKV" },
  { value: "avi", label: "AVI" },
  { value: "gif", label: "Animated GIF" },
  { value: "animated_webp", label: "Animated WebP" },
];

export const AUDIO_OUTPUT_FORMATS: { value: AudioFormat; label: string }[] = [
  { value: "mp3", label: "MP3 Audio" },
  { value: "aac", label: "AAC (M4A)" },
  { value: "opus", label: "OGG (Opus)" },
  { value: "wav", label: "WAV (Lossless)" },
  { value: "flac", label: "FLAC (Lossless)" },
];

export const DEFAULT_SETTINGS: ConversionSettings = {
  image: {
    format: "webp",
    quality: 82,
    lossless: false,
    resize: { mode: "original" },
    neverUpscale: true,
    stripMetadata: true,
    targetSizeKb: null,
    rotate: 0,
    flipHorizontal: false,
    flipVertical: false,
    cropAspect: null,
    customCrop: null,
    padAspect: null,
    padBlur: false,
    autoTrimBorder: false,
    autoTrimTolerance: 12,
    cornerRadiusPercent: 0,
    framePaddingPx: 0,
    frameGradient: "none",
    frameStyle: "plain",
    dropShadow: false,
    grayscale: false,
    sharpen: false,
    autoLevels: false,
    filterPreset: "none",
    filterIntensity: 1.0,
    lutPath: null,
    blurSigma: 0,
    pixelateBlock: 0,
    vignetteStrength: 0,
    brightness: 0,
    contrast: 0,
    saturation: 0,
    temperature: 0,
    tint: 0,
    exposure: 0,
    shadows: 0,
    highlights: 0,
    clarity: 0,
    grainStrength: 0,
    hueShift: 0,
    splitTone: null,
    halationStrength: 0,
    chromaticAberrationPx: 0,
    dehaze: 0,
    borderPx: 0,
    borderHex: "#ffffff",
    fineRotateDeg: 0,
    tiltShift: 0,
    colorSplashHue: null,
    colorSplashTolerance: 28,
    posterizeLevels: 0,
    ortonGlow: 0,
    sketchStrength: 0,
    halftoneDotPx: 0,
    radialBlur: 0,
    solarizeThreshold: 0,
    embossStrength: 0,
    autoWhiteBalance: false,
    lightLeak: 0,
    qrOverlay: null,
    lensDistortion: 0,
    reflectionPercent: 0,
    bloomStrength: 0,
    perspectiveTilt: 0,
    mistStrength: 0,
    detailEnhance: 0,
    backgroundHex: "#ffffff",
    watermark: null,
    textWatermark: null,
    blurRegions: [],
    removeBgColor: null,
    removeBgTolerance: 24,
    replaceBgImage: null,
    extraFormats: [],
    captionText: null,
    duotone: null,
  },
  video: {
    target: { kind: "video", format: "mp4_h264" },
    quality: 75,
    useHardwareAccel: true,
    resize: { mode: "original" },
    neverUpscale: true,
    gifFps: 15,
    audioBitrateKbps: 192,
    stripMetadata: true,
    targetSizeMb: null,
    trimStartSecs: null,
    trimEndSecs: null,
    muteAudio: false,
    maxFps: null,
    speed: 1.0,
    rotate: 0,
    flipHorizontal: false,
    normalizeLoudness: false,
    sampleRateHz: null,
    mono: false,
    subtitlePath: null,
    replaceAudioPath: null,
    watermark: null,
    textWatermark: null,
    watermarkStartSecs: null,
    watermarkEndSecs: null,
    fadeInSecs: null,
    fadeOutSecs: null,
    trimSilence: false,
    playbackMode: "normal",
    aspectReframe: "none",
    remuxOnly: false,
    denoiseAudio: false,
    deinterlace: false,
    videoSharpen: false,
    audioGainDb: 0,
    colorFilter: "none",
    lutPath: null,
    stabilize: false,
    reframeCrop: false,
    videoFade: false,
    autoCropBlack: false,
    audioPitchSemitones: 0,
    videoVignette: false,
    flipVertical: false,
    audioEq: "none",
    captionText: null,
    brightness: 0,
    contrast: 1,
    saturation: 1,
    audioCompress: false,
    videoGrayscale: false,
    videoBlur: 0,
    loopCount: 1,
    videoGrain: 0,
    audioHighpass: false,
    videoDenoise: false,
    cinemaBars: false,
    audioStereoWiden: false,
    videoGamma: 1,
    videoDeflicker: false,
    audioLimiter: false,
    customCrop: null,
    videoTemperature: 0,
    videoPixelate: 0,
    audioReverb: false,
    audioGate: false,
    videoNegate: false,
    videoEdgeDetect: false,
    subtitlePosition: "social_safe",
    subtitleStyle: "viral_pill",
    subtitleSizePercent: 4.2,
    subtitleOffsetSecs: 0,
    subtitleSoftMux: false,
    mixAudioVolume: null,
    videoHueDeg: 0,
    videoMotionBlur: false,
    audioChorus: false,
    videoRgbShift: 0,
    videoNoir: false,
    audioMuffle: false,
    subtitleKaraoke: false,
    subtitleAccentHex: "#facc15",
    progressBarHex: null,
    qrOverlay: null,
    audioWaveHex: null,
    lowerThird: null,
  },
  pdf: {
    dpi: 150,
    pageRange: "",
  },
  output: {
    outputDir: null,
    suffix: "",
    renameTemplate: "",
    preserveFolderStructure: false,
    overwrite: false,
    trashOriginals: false,
    bundleZip: false,
  },
  branding: { ...DEFAULT_BRANDING, customTags: [] },
  maxCpuThreads: null,
  maxConcurrentVideos: null,
};

export function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, i);
  return `${val >= 100 || i === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[i]}`;
}

export function formatDuration(secs: number | null): string {
  if (secs == null || !Number.isFinite(secs)) return "";
  const total = Math.round(secs);
  const mins = Math.floor(total / 60);
  const rem = total % 60;
  return `${mins}:${rem.toString().padStart(2, "0")}`;
}

export function targetLabelForItem(
  item: QueueItem,
  settings: ConversionSettings
): string {
  if (item.mediaKind === "image" || item.mediaKind === "pdf") {
    const fmt = item.overrideImageFormat ?? settings.image.format;
    return (
      IMAGE_OUTPUT_FORMATS.find((f) => f.value === fmt)?.label ??
      fmt.toUpperCase()
    );
  }
  const target = item.overrideVideoTarget ?? settings.video.target;
  if (target.kind === "video") {
    return (
      VIDEO_OUTPUT_FORMATS.find((f) => f.value === target.format)?.label ??
      "VIDEO"
    );
  }
  return (
    AUDIO_OUTPUT_FORMATS.find((f) => f.value === target.format)?.label ??
    "AUDIO"
  );
}

// --- Wandel v7.9: Offline Text-to-Speech & Unified On-Demand AI Model Manager ---

export type AiModelCategory = "tts" | "llm" | "stt";
export type TtsEngineKind = "auto" | "system" | "piper" | "kokoro";
export type TtsAudioFormat = "mp3" | "wav" | "m4a" | "flac" | "ogg";

export interface AiModelFileSpec {
  fileName: string;
  primaryUrl: string;
  fallbackUrl?: string | null;
  sha256?: string | null;
  sizeBytes: number;
}

export interface AiModelSpec {
  id: string;
  name: string;
  category: AiModelCategory;
  mode: string;
  language: string;
  quality: string;
  description: string;
  totalSizeBytes: number;
  files: AiModelFileSpec[];
}

export interface AiModelStatus {
  spec: AiModelSpec;
  installed: boolean;
  installedBytes: number;
  partialBytes: number;
  localPath?: string | null;
  runtimeInstalled: boolean;
}

export interface ModelDownloadProgress {
  modelId: string;
  category: AiModelCategory;
  fileName: string;
  stage:
    | "connecting"
    | "downloading"
    | "verifying_sha256"
    | "extracting"
    | "complete"
    | "cancelled"
    | "error"
    | string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  speedBytesPerSec: number;
  etaSecs?: number | null;
  activeMirror: string;
  message?: string | null;
}

export interface TtsVoiceInfo {
  id: string;
  name: string;
  language: string;
  engine: TtsEngineKind;
  installed: boolean;
  quality: string;
}

export interface TtsOptions {
  text: string;
  engine: TtsEngineKind;
  voiceId?: string | null;
  speed: number;
  pitchSemitones: number;
  format: TtsAudioFormat;
  normalizeLufs: boolean;
  generateSrt: boolean;
  branding: MediaBrandingSettings;
}

export interface TtsResult {
  outputPath: string;
  srtPath?: string | null;
  durationSecs: number;
  outputBytes: number;
  engineUsed: string;
  voiceUsed: string;
}

export interface TranscribeOptions {
  modelId: string | null;
  /** ISO language code, or null to detect it automatically. */
  language: string | null;
  translateToEnglish: boolean;
  startSecs: number;
  endSecs: number | null;
  maxChars: number;
}

export interface TranscribeProgress {
  stage: "preparing" | "transcribing" | "complete";
  percent: number;
  latestText?: string | null;
}

export interface TranscriptResult {
  /** Cue times are seconds in the source file. */
  cues: SubtitleCue[];
  text: string;
  durationSecs: number;
  modelUsed: string;
}
