import { useState } from "react";
import {
  Crop,
  Download,
  FileText,
  Film,
  FlipHorizontal2,
  FlipVertical2,
  Folder,
  Frame,
  Image as ImageIcon,
  Maximize2,
  Plus,
  RotateCcw,
  RotateCw,
  Scissors,
  ShieldCheck,
  Sliders,
  Sparkles,
  Stamp,
  Trash2,
  Upload,
  Volume2,
  VolumeX,
  Wand2,
  X,
  Zap,
} from "lucide-react";
import {
  AUDIO_OUTPUT_FORMATS,
  AspectCrop,
  AudioEqPreset,
  AudioFormat,
  ConversionSettings,
  CustomPreset,
  DEFAULT_BRANDING,
  FrameGradient,
  FrameStyle,
  HardwareCapabilities,
  IMAGE_OUTPUT_FORMATS,
  ImageFormat,
  Preset,
  ResizeMode,
  VIDEO_OUTPUT_FORMATS,
  VideoAspectReframe,
  VideoColorFilter,
  VideoFormat,
  VideoPlaybackMode,
  WatermarkPosition,
} from "../types";
import { CustomTagsEditor } from "./CustomTagsEditor";
import { FilterGallery } from "./FilterGallery";
import { SectionAccordion } from "./SectionAccordion";
import { WatermarkControls } from "./WatermarkControls";

interface SettingsPanelProps {
  settings: ConversionSettings;
  activePreset: string | null;
  customPresets: CustomPreset[];
  hardware: HardwareCapabilities | null;
  imageCount: number;
  pdfCount: number;
  videoCount: number;
  previewImagePath?: string | null;
  disabled: boolean;
  minimizeToTray: boolean;
  onToggleMinimizeToTray: (enabled: boolean) => void;
  onChange: (next: ConversionSettings) => void;
  onApplyPreset: (preset: Preset) => void;
  onApplyCustomPreset: (preset: CustomPreset) => void;
  onSaveCustomPreset: (name: string) => void;
  onDeleteCustomPreset: (id: string) => void;
  onExportPresets: () => void;
  onImportPresets: () => void;
  onResetSettings: () => void;
  onPickOutputDir: () => void;
  onPickWatermark: () => void;
  onPickReplaceBgImage: () => void;
  onPickImageLut: () => void;
  onPickVideoLut: () => void;
  onPickVideoWatermark: () => void;
  onPickSubtitle: () => void;
  onEditSubtitles: () => void;
  onAutoTranscript: () => void;
  onPickReplaceAudio: () => void;
  onOpenVisualCrop?: (kind: "image" | "video") => void;
}

type SectionId =
  | "img_transform"
  | "img_color"
  | "img_frame"
  | "img_watermark"
  | "vid_trim"
  | "vid_reframe"
  | "vid_audio"
  | "resize"
  | "output"
  | "branding";

export function SettingsPanel({
  settings,
  activePreset,
  customPresets,
  hardware,
  imageCount,
  pdfCount,
  videoCount,
  previewImagePath,
  disabled,
  minimizeToTray,
  onToggleMinimizeToTray,
  onChange,
  onApplyPreset,
  onApplyCustomPreset,
  onSaveCustomPreset,
  onDeleteCustomPreset,
  onExportPresets,
  onImportPresets,
  onResetSettings,
  onPickOutputDir,
  onPickWatermark,
  onPickReplaceBgImage,
  onPickImageLut,
  onPickVideoLut,
  onPickVideoWatermark,
  onPickSubtitle,
  onEditSubtitles,
  onAutoTranscript,
  onPickReplaceAudio,
  onOpenVisualCrop,
}: SettingsPanelProps) {
  const [manualTab, setManualTab] = useState<"image" | "video">("image");
  const [openSections, setOpenSections] = useState<Record<SectionId, boolean>>({
    img_transform: false,
    img_color: false,
    img_frame: false,
    img_watermark: false,
    vid_trim: false,
    vid_reframe: false,
    vid_audio: false,
    resize: false,
    output: false,
    branding: false,
  });
  const [savingPreset, setSavingPreset] = useState(false);
  const [newPresetName, setNewPresetName] = useState("");

  const toggleSection = (id: SectionId) =>
    setOpenSections((prev) => ({ ...prev, [id]: !prev[id] }));

  const activeTab: "image" | "video" =
    imageCount > 0 && videoCount === 0
      ? "image"
      : videoCount > 0 && imageCount === 0
      ? "video"
      : manualTab;

  const imgFormatMeta = IMAGE_OUTPUT_FORMATS.find(
    (f) => f.value === settings.image.format
  );

  const updateImage = (patch: Partial<ConversionSettings["image"]>) =>
    onChange({ ...settings, image: { ...settings.image, ...patch } });

  const updateVideo = (patch: Partial<ConversionSettings["video"]>) =>
    onChange({ ...settings, video: { ...settings.video, ...patch } });

  const updateOutput = (patch: Partial<ConversionSettings["output"]>) =>
    onChange({ ...settings, output: { ...settings.output, ...patch } });

  const currentResize =
    activeTab === "image" ? settings.image.resize : settings.video.resize;
  const currentNeverUpscale =
    activeTab === "image"
      ? settings.image.neverUpscale
      : settings.video.neverUpscale;

  const setResize = (resize: ResizeMode) => {
    if (activeTab === "image") updateImage({ resize });
    else updateVideo({ resize });
  };

  const setNeverUpscale = (neverUpscale: boolean) => {
    if (activeTab === "image") updateImage({ neverUpscale });
    else updateVideo({ neverUpscale });
  };

  // Compute active modifier chips & per-section counts so users always see what's enabled
  const img = settings.image;
  const vid = settings.video;

  const imgTransformCount =
    (img.rotate > 0 ? 1 : 0) +
    (img.flipHorizontal ? 1 : 0) +
    (img.flipVertical ? 1 : 0) +
    (img.cropAspect ? 1 : 0) +
    (img.customCrop ? 1 : 0) +
    (img.autoTrimBorder ? 1 : 0) +
    (img.padAspect ? 1 : 0);

  const imgColorCount =
    (img.filterPreset !== "none" ? 1 : 0) +
    (img.grayscale ? 1 : 0) +
    (img.sharpen ? 1 : 0) +
    (img.autoLevels ? 1 : 0) +
    (img.brightness !== 0 ? 1 : 0) +
    (img.contrast !== 0 ? 1 : 0) +
    (img.saturation !== 0 ? 1 : 0) +
    ((img.temperature ?? 0) !== 0 ? 1 : 0) +
    ((img.tint ?? 0) !== 0 ? 1 : 0) +
    ((img.exposure ?? 0) !== 0 ? 1 : 0) +
    ((img.shadows ?? 0) !== 0 ? 1 : 0) +
    ((img.highlights ?? 0) !== 0 ? 1 : 0) +
    ((img.clarity ?? 0) !== 0 ? 1 : 0) +
    ((img.grainStrength ?? 0) > 0 ? 1 : 0) +
    ((img.hueShift ?? 0) !== 0 ? 1 : 0) +
    (img.splitTone ? 1 : 0) +
    ((img.halationStrength ?? 0) > 0 ? 1 : 0) +
    ((img.chromaticAberrationPx ?? 0) > 0 ? 1 : 0) +
    ((img.dehaze ?? 0) > 0 ? 1 : 0) +
    ((img.fineRotateDeg ?? 0) !== 0 ? 1 : 0) +
    ((img.tiltShift ?? 0) > 0 ? 1 : 0) +
    (img.colorSplashHue != null ? 1 : 0) +
    ((img.posterizeLevels ?? 0) >= 2 ? 1 : 0) +
    ((img.ortonGlow ?? 0) > 0 ? 1 : 0) +
    ((img.sketchStrength ?? 0) > 0 ? 1 : 0) +
    ((img.halftoneDotPx ?? 0) >= 4 ? 1 : 0) +
    ((img.radialBlur ?? 0) > 0 ? 1 : 0) +
    ((img.solarizeThreshold ?? 0) >= 32 ? 1 : 0) +
    ((img.embossStrength ?? 0) > 0 ? 1 : 0) +
    ((img.oilPaintRadius ?? 0) >= 1 ? 1 : 0) +
    ((img.thermalStrength ?? 0) > 0 ? 1 : 0) +
    ((img.ditherLevels ?? 0) >= 2 ? 1 : 0) +
    ((img.cyanotypeStrength ?? 0) > 0 ? 1 : 0) +
    ((img.anaglyphPx ?? 0) >= 2 ? 1 : 0) +
    ((img.neonEdges ?? 0) > 0 ? 1 : 0) +
    (img.kaleidoscope ? 1 : 0) +
    ((img.stencilThreshold ?? 0) >= 32 ? 1 : 0) +
    ((img.scanlines ?? 0) > 0 ? 1 : 0) +
    (img.channelSwap && img.channelSwap !== "none" ? 1 : 0) +
    (img.autoWhiteBalance ? 1 : 0) +
    ((img.lightLeak ?? 0) > 0 ? 1 : 0) +
    (Math.abs(img.lensDistortion ?? 0) > 0.01 ? 1 : 0) +
    ((img.reflectionPercent ?? 0) >= 5 ? 1 : 0) +
    ((img.bloomStrength ?? 0) > 0.01 ? 1 : 0) +
    ((img.mistStrength ?? 0) > 0.01 ? 1 : 0) +
    ((img.detailEnhance ?? 0) > 0.01 ? 1 : 0) +
    (Math.abs(img.perspectiveTilt ?? 0) > 0.01 ? 1 : 0) +
    (img.blurSigma > 0 ? 1 : 0) +
    (img.pixelateBlock > 0 ? 1 : 0) +
    (img.vignetteStrength > 0 ? 1 : 0) +
    (img.removeBgColor ? 1 : 0) +
    (img.replaceBgImage ? 1 : 0) +
    (img.lutPath ? 1 : 0) +
    (img.duotone ? 1 : 0);

  const imgFrameCount =
    (img.cornerRadiusPercent > 0 ? 1 : 0) +
    ((img.borderPx ?? 0) > 0 ? 1 : 0) +
    (img.framePaddingPx > 0 ? 1 : 0);

  const imgWatermarkCount =
    (img.watermark ? 1 : 0) +
    (img.textWatermark ? 1 : 0) +
    (img.qrOverlay?.content.trim() ? 1 : 0);

  const vidTrimCount =
    (vid.trimStartSecs != null ? 1 : 0) +
    (vid.trimEndSecs != null ? 1 : 0) +
    (vid.targetSizeMb != null ? 1 : 0) +
    (vid.maxFps != null ? 1 : 0) +
    (vid.playbackMode !== "normal" ? 1 : 0) +
    ((vid.loopCount ?? 1) > 1 ? 1 : 0) +
    (vid.speed !== 1 ? 1 : 0);

  const vidReframeCount =
    (vid.aspectReframe !== "none" ? 1 : 0) +
    (vid.rotate > 0 ? 1 : 0) +
    (vid.flipHorizontal ? 1 : 0) +
    (vid.flipVertical ? 1 : 0) +
    (vid.deinterlace ? 1 : 0) +
    (vid.videoSharpen ? 1 : 0) +
    (vid.stabilize ? 1 : 0) +
    (vid.autoCropBlack ? 1 : 0) +
    (vid.videoFade ? 1 : 0) +
    (vid.videoVignette ? 1 : 0) +
    (vid.captionText?.trim() ? 1 : 0) +
    ((vid.brightness ?? 0) !== 0 ? 1 : 0) +
    ((vid.contrast ?? 1) !== 1 ? 1 : 0) +
    ((vid.saturation ?? 1) !== 1 ? 1 : 0) +
    (vid.videoGrayscale ? 1 : 0) +
    ((vid.videoBlur ?? 0) > 0 ? 1 : 0) +
    ((vid.videoGrain ?? 0) > 0 ? 1 : 0) +
    (vid.videoDenoise ? 1 : 0) +
    (vid.cinemaBars ? 1 : 0) +
    ((vid.videoGamma ?? 1) !== 1 ? 1 : 0) +
    (vid.videoDeflicker ? 1 : 0) +
    (vid.customCrop ? 1 : 0) +
    ((vid.videoTemperature ?? 0) !== 0 ? 1 : 0) +
    ((vid.videoPixelate ?? 0) >= 4 ? 1 : 0) +
    (vid.videoNegate ? 1 : 0) +
    (vid.videoEdgeDetect ? 1 : 0) +
    (Math.abs(vid.videoHueDeg ?? 0) > 0.5 ? 1 : 0) +
    (vid.videoMotionBlur ? 1 : 0) +
    ((vid.videoRgbShift ?? 0) >= 1 ? 1 : 0) +
    (vid.videoNoir ? 1 : 0) +
    (vid.progressBarHex ? 1 : 0) +
    (vid.audioWaveHex ? 1 : 0) +
    (vid.lowerThird?.title.trim() ? 1 : 0) +
    (vid.qrOverlay?.content.trim() ? 1 : 0) +
    (vid.colorFilter && vid.colorFilter !== "none" ? 1 : 0) +
    (vid.lutPath ? 1 : 0);

  const vidAudioCount =
    (vid.muteAudio ? 1 : 0) +
    (vid.denoiseAudio ? 1 : 0) +
    (vid.audioHighpass ? 1 : 0) +
    (vid.audioGate ? 1 : 0) +
    (vid.audioChorus ? 1 : 0) +
    (vid.audioMuffle ? 1 : 0) +
    (vid.audioCompress ? 1 : 0) +
    (vid.audioStereoWiden ? 1 : 0) +
    (vid.audioLimiter ? 1 : 0) +
    (vid.audioReverb ? 1 : 0) +
    (vid.normalizeLoudness ? 1 : 0) +
    (vid.trimSilence ? 1 : 0) +
    (vid.audioGainDb !== 0 ? 1 : 0) +
    ((vid.audioPitchSemitones ?? 0) !== 0 ? 1 : 0) +
    (vid.audioEq && vid.audioEq !== "none" ? 1 : 0) +
    (vid.fadeInSecs != null ? 1 : 0) +
    (vid.fadeOutSecs != null ? 1 : 0) +
    (vid.subtitlePath ? 1 : 0) +
    (vid.replaceAudioPath ? 1 : 0) +
    (vid.watermark ? 1 : 0) +
    (vid.textWatermark ? 1 : 0);

  const outputCount =
    (settings.output.outputDir ? 1 : 0) +
    (settings.output.trashOriginals ? 1 : 0) +
    (settings.output.bundleZip ? 1 : 0) +
    (settings.output.renameTemplate ? 1 : 0) +
    (settings.output.suffix ? 1 : 0);

  const activeChips: { label: string; clear: () => void }[] =
    activeTab === "image"
      ? [
          ...(img.rotate > 0
            ? [{ label: `Rotate ${img.rotate}°`, clear: () => updateImage({ rotate: 0 }) }]
            : []),
          ...(img.cropAspect
            ? [{ label: `Crop ${img.cropAspect}`, clear: () => updateImage({ cropAspect: null }) }]
            : []),
          ...(img.customCrop
            ? [
                {
                  label: `Custom Crop (${Math.round(img.customCrop.width * 100)}%×${Math.round(img.customCrop.height * 100)}%)`,
                  clear: () => updateImage({ customCrop: null }),
                },
              ]
            : []),
          ...(img.autoTrimBorder
            ? [{ label: "Auto-Trim", clear: () => updateImage({ autoTrimBorder: false }) }]
            : []),
          ...(img.autoLevels
            ? [{ label: "Auto-Levels", clear: () => updateImage({ autoLevels: false }) }]
            : []),
          ...(img.filterPreset !== "none"
            ? [{ label: `Look: ${img.filterPreset}`, clear: () => updateImage({ filterPreset: "none" }) }]
            : []),
          ...(img.framePaddingPx > 0
            ? [{ label: `Frame ${img.framePaddingPx}px`, clear: () => updateImage({ framePaddingPx: 0 }) }]
            : []),
          ...(img.frameStyle && img.frameStyle !== "plain"
            ? [{ label: `Mockup: ${img.frameStyle.replace("_", " ")}`, clear: () => updateImage({ frameStyle: "plain" }) }]
            : []),
          ...(img.textWatermark
            ? [{ label: img.textWatermark.tiled ? "Tiled Watermark" : "Text Watermark", clear: () => updateImage({ textWatermark: null }) }]
            : []),
          ...(img.watermark
            ? [{ label: "Logo Watermark", clear: () => updateImage({ watermark: null }) }]
            : []),
          ...((img.blurRegions?.length ?? 0) > 0
            ? [{ label: `${img.blurRegions!.length} Redact Blur`, clear: () => updateImage({ blurRegions: [] }) }]
            : []),
          ...(img.removeBgColor
            ? [{ label: `Remove BG (${img.removeBgColor})`, clear: () => updateImage({ removeBgColor: null }) }]
            : []),
          ...(img.replaceBgImage
            ? [{ label: "Green Screen BG", clear: () => updateImage({ replaceBgImage: null }) }]
            : []),
          ...(img.lutPath
            ? [{ label: `LUT: ${img.lutPath.split(/[\\/]/).pop()}`, clear: () => updateImage({ lutPath: null }) }]
            : []),
          ...((img.extraFormats?.length ?? 0) > 0
            ? [{ label: `+${img.extraFormats!.length} Extra Format${img.extraFormats!.length === 1 ? "" : "s"}`, clear: () => updateImage({ extraFormats: [] }) }]
            : []),
          ...(img.captionText?.trim()
            ? [{ label: "Caption Bar", clear: () => updateImage({ captionText: null }) }]
            : []),
          ...(img.duotone
            ? [{ label: "Duotone", clear: () => updateImage({ duotone: null }) }]
            : []),
          ...(img.splitTone
            ? [{ label: "Split-Tone", clear: () => updateImage({ splitTone: null }) }]
            : []),
        ]
      : [
          ...(vid.remuxOnly
            ? [{ label: "Fast Remux", clear: () => updateVideo({ remuxOnly: false }) }]
            : []),
          ...(vid.watermark
            ? [{ label: "Video Logo WM", clear: () => updateVideo({ watermark: null }) }]
            : []),
          ...(vid.textWatermark
            ? [
                {
                  label: vid.textWatermark.tiled ? "Video Tiled WM" : "Video Text WM",
                  clear: () => updateVideo({ textWatermark: null }),
                },
              ]
            : []),
          ...(vid.aspectReframe !== "none"
            ? [{ label: `Reframe ${vid.aspectReframe}`, clear: () => updateVideo({ aspectReframe: "none" }) }]
            : []),
          ...(vid.customCrop
            ? [
                {
                  label: `Video Crop (${Math.round(vid.customCrop.width * 100)}%×${Math.round(vid.customCrop.height * 100)}%)`,
                  clear: () => updateVideo({ customCrop: null }),
                },
              ]
            : []),
          ...(vid.playbackMode !== "normal"
            ? [{ label: vid.playbackMode, clear: () => updateVideo({ playbackMode: "normal" }) }]
            : []),
          ...(vid.speed !== 1
            ? [{ label: `${vid.speed}× Speed`, clear: () => updateVideo({ speed: 1 }) }]
            : []),
          ...(vid.denoiseAudio
            ? [{ label: "Voice Denoise", clear: () => updateVideo({ denoiseAudio: false }) }]
            : []),
          ...(vid.normalizeLoudness
            ? [{ label: "EBU R128", clear: () => updateVideo({ normalizeLoudness: false }) }]
            : []),
          ...(vid.trimSilence
            ? [{ label: "Trim Silence", clear: () => updateVideo({ trimSilence: false }) }]
            : []),
          ...(vid.audioGainDb !== 0
            ? [{ label: `${vid.audioGainDb > 0 ? "+" : ""}${vid.audioGainDb}dB`, clear: () => updateVideo({ audioGainDb: 0 }) }]
            : []),
          ...(vid.muteAudio
            ? [{ label: "Muted", clear: () => updateVideo({ muteAudio: false }) }]
            : []),
        ];

  return (
    <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-contain pb-4 pr-1">
      {/* Quick Presets */}
      <div>
        <div className="mb-2 flex items-center justify-between">
          <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-400">
            <Sparkles className="h-3.5 w-3.5 text-indigo-500" />
            Presets
          </div>
          <div className="flex items-center gap-1">
            {customPresets.length > 0 && (
              <button
                type="button"
                disabled={disabled}
                onClick={onExportPresets}
                className="rounded-md p-1 text-zinc-400 transition hover:bg-zinc-200/70 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-200 cursor-pointer"
                title="Export custom presets to JSON"
              >
                <Download className="h-3 w-3" />
              </button>
            )}
            <button
              type="button"
              disabled={disabled}
              onClick={onImportPresets}
              className="rounded-md p-1 text-zinc-400 transition hover:bg-zinc-200/70 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-200 cursor-pointer"
              title="Import custom presets from JSON"
            >
              <Upload className="h-3 w-3" />
            </button>
            <button
              type="button"
              disabled={disabled}
              onClick={onResetSettings}
              className="rounded-md p-1 text-zinc-400 transition hover:bg-zinc-200/70 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-200 cursor-pointer"
              title="Reset all conversion settings to defaults"
            >
              <RotateCcw className="h-3 w-3" />
            </button>
            <button
              type="button"
              disabled={disabled}
              onClick={() => setSavingPreset((v) => !v)}
              className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-indigo-600 transition hover:bg-indigo-500/10 dark:text-indigo-400 cursor-pointer"
              title="Save current settings as a custom preset"
            >
              <Plus className="h-3 w-3" />
              Save
            </button>
          </div>
        </div>

        {savingPreset && (
          <form
            className="mb-2 flex gap-1.5"
            onSubmit={(e) => {
              e.preventDefault();
              const trimmed = newPresetName.trim();
              if (!trimmed) return;
              onSaveCustomPreset(trimmed);
              setNewPresetName("");
              setSavingPreset(false);
            }}
          >
            <input
              type="text"
              placeholder="Preset name..."
              value={newPresetName}
              onChange={(e) => setNewPresetName(e.target.value)}
              autoFocus
              className="min-w-0 flex-1 rounded-lg border border-indigo-500/50 bg-white px-2.5 py-1 text-xs text-zinc-900 outline-none dark:bg-zinc-900 dark:text-zinc-100"
            />
            <button
              type="submit"
              className="rounded-lg bg-indigo-600 px-2.5 py-1 text-xs font-semibold text-white hover:bg-indigo-500 cursor-pointer"
            >
              Add
            </button>
          </form>
        )}

        <div className="grid grid-cols-3 gap-1.5">
          {(
            [
              { id: "web_optimized", label: "Web" },
              { id: "high_quality", label: "High Quality" },
              { id: "small_size", label: "Small Size" },
            ] as { id: Preset; label: string }[]
          ).map((p) => (
            <button
              key={p.id}
              type="button"
              disabled={disabled}
              onClick={() => onApplyPreset(p.id)}
              className={`rounded-xl px-2.5 py-2 text-xs font-medium transition cursor-pointer disabled:opacity-50 ${
                activePreset === p.id
                  ? "bg-indigo-600 text-white shadow-sm shadow-indigo-500/25"
                  : "border border-zinc-200 bg-white text-zinc-700 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300 dark:hover:bg-zinc-800"
              }`}
            >
              {p.label}
            </button>
          ))}
        </div>

        {customPresets.length > 0 && (
          <div className="mt-1.5 flex flex-wrap gap-1.5">
            {customPresets.map((cp) => (
              <div
                key={cp.id}
                className={`inline-flex items-center gap-1 rounded-lg border pl-2 pr-1 py-1 text-[11px] font-medium transition ${
                  activePreset === cp.id
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                <button
                  type="button"
                  disabled={disabled}
                  onClick={() => onApplyCustomPreset(cp)}
                  className="cursor-pointer"
                >
                  {cp.name}
                </button>
                <button
                  type="button"
                  disabled={disabled}
                  onClick={() => onDeleteCustomPreset(cp.id)}
                  className="rounded p-0.5 opacity-60 hover:opacity-100 cursor-pointer"
                  title="Delete preset"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Media Type Switcher */}
      <div className="grid grid-cols-2 rounded-xl bg-zinc-200/70 p-1 dark:bg-zinc-900">
        <button
          type="button"
          onClick={() => setManualTab("image")}
          className={`flex items-center justify-center gap-1.5 rounded-lg py-1.5 text-xs font-semibold transition cursor-pointer ${
            activeTab === "image"
              ? "bg-white text-zinc-900 shadow-sm dark:bg-zinc-800 dark:text-zinc-100"
              : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400 dark:hover:text-zinc-200"
          }`}
        >
          <ImageIcon className="h-3.5 w-3.5" />
          Images {imageCount > 0 ? `(${imageCount})` : ""}
        </button>
        <button
          type="button"
          onClick={() => setManualTab("video")}
          className={`flex items-center justify-center gap-1.5 rounded-lg py-1.5 text-xs font-semibold transition cursor-pointer ${
            activeTab === "video"
              ? "bg-white text-zinc-900 shadow-sm dark:bg-zinc-800 dark:text-zinc-100"
              : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400 dark:hover:text-zinc-200"
          }`}
        >
          <Film className="h-3.5 w-3.5" />
          Video &amp; Audio {videoCount > 0 ? `(${videoCount})` : ""}
        </button>
      </div>

      {/* Active Modifiers Strip (prevents hidden forgotten filters) */}
      {activeChips.length > 0 && (
        <div className="flex flex-wrap items-center gap-1 rounded-xl border border-indigo-500/20 bg-indigo-500/5 px-2.5 py-2">
          {activeChips.map((chip) => (
            <button
              key={chip.label}
              type="button"
              disabled={disabled}
              onClick={chip.clear}
              className="inline-flex items-center gap-1 rounded-md bg-indigo-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-indigo-700 transition hover:bg-indigo-500/25 dark:text-indigo-300 cursor-pointer"
              title="Click to turn off"
            >
              {chip.label}
              <X className="h-2.5 w-2.5" />
            </button>
          ))}
        </div>
      )}

      {/* Essentials & Progressive-Disclosure Accordions */}
      {activeTab === "image" ? (
        <div className="space-y-3">
          {pdfCount > 0 && (
            <div className="space-y-2 rounded-xl border border-rose-500/25 bg-rose-500/5 p-3">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-rose-600 dark:text-rose-400">
                <FileText className="h-3.5 w-3.5" />
                PDF → Images ({pdfCount})
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block text-[10px] text-zinc-500">
                    Render DPI
                  </label>
                  <select
                    disabled={disabled}
                    value={settings.pdf.dpi}
                    onChange={(e) =>
                      onChange({
                        ...settings,
                        pdf: { ...settings.pdf, dpi: Number(e.target.value) },
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1.5 text-xs text-zinc-900 outline-none dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
                  >
                    <option value={72}>72 DPI (Screen)</option>
                    <option value={150}>150 DPI (Standard)</option>
                    <option value={300}>300 DPI (Print HD)</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-[10px] text-zinc-500">
                    Pages (optional)
                  </label>
                  <input
                    type="text"
                    placeholder="All (e.g. 1-5)"
                    disabled={disabled}
                    value={settings.pdf.pageRange}
                    onChange={(e) =>
                      onChange({
                        ...settings,
                        pdf: { ...settings.pdf, pageRange: e.target.value },
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1.5 text-xs text-zinc-900 outline-none dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
                  />
                </div>
              </div>
            </div>
          )}

          {/* Output Format */}
          <div>
            <label className="mb-1.5 block text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Output Format
            </label>
            <div className="grid grid-cols-5 gap-1.5">
              {IMAGE_OUTPUT_FORMATS.map((fmt) => (
                <button
                  key={fmt.value}
                  type="button"
                  disabled={disabled}
                  onClick={() =>
                    updateImage({ format: fmt.value as ImageFormat })
                  }
                  className={`rounded-lg py-1.5 text-[11px] font-semibold transition cursor-pointer disabled:opacity-50 ${
                    img.format === fmt.value
                      ? "bg-indigo-600 text-white shadow-sm"
                      : "border border-zinc-200 bg-white text-zinc-700 hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                  }`}
                >
                  {fmt.label}
                </button>
              ))}
            </div>

            {/* Also Export As (Single-Decode Multi-Format Fan-Out) */}
            <div className="mt-2 flex flex-wrap items-center gap-1">
              <span className="text-[10px] font-medium text-zinc-500">
                Also export:
              </span>
              {(["webp", "avif", "jpg", "png"] as ImageFormat[])
                .filter((f) => f !== img.format)
                .map((extraFmt) => {
                  const active = (img.extraFormats ?? []).includes(extraFmt);
                  return (
                    <button
                      key={extraFmt}
                      type="button"
                      disabled={disabled}
                      onClick={() => {
                        const prev = img.extraFormats ?? [];
                        const next = active
                          ? prev.filter((f) => f !== extraFmt)
                          : [...prev, extraFmt];
                        updateImage({ extraFormats: next });
                      }}
                      className={`rounded-md px-1.5 py-0.5 text-[10px] font-semibold uppercase transition cursor-pointer disabled:opacity-50 ${
                        active
                          ? "bg-emerald-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-500 hover:border-emerald-400 hover:text-emerald-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                      }`}
                    >
                      +{extraFmt}
                    </button>
                  );
                })}
            </div>
          </div>

          {/* Quality / Lossless / Target Size */}
          {imgFormatMeta?.supportsQuality && (
            <div className="space-y-2 rounded-xl border border-zinc-200/80 bg-white/70 p-3 dark:border-zinc-800/80 dark:bg-zinc-900/40">
              <div className="flex items-center justify-between text-xs">
                <span className="font-medium text-zinc-600 dark:text-zinc-400">
                  Quality
                </span>
                <span className="font-semibold text-indigo-600 dark:text-indigo-400">
                  {img.lossless ? "Lossless" : `${img.quality}%`}
                </span>
              </div>
              <input
                type="range"
                min={10}
                max={100}
                value={img.quality}
                disabled={disabled || img.lossless}
                onChange={(e) =>
                  updateImage({ quality: Number(e.target.value) })
                }
                className="w-full accent-indigo-600 disabled:opacity-40"
              />
              {imgFormatMeta.supportsLossless &&
                img.format !== "png" &&
                img.format !== "bmp" &&
                img.format !== "tiff" && (
                  <label className="flex items-center justify-between pt-0.5 text-[11px] font-medium text-zinc-600 dark:text-zinc-400 cursor-pointer">
                    <span>Lossless compression</span>
                    <input
                      type="checkbox"
                      checked={img.lossless}
                      disabled={disabled}
                      onChange={(e) =>
                        updateImage({ lossless: e.target.checked })
                      }
                      className="h-3.5 w-3.5 accent-indigo-600"
                    />
                  </label>
                )}
              {!img.lossless && (
                <div className="flex items-center gap-2 pt-1">
                  <span className="text-[11px] text-zinc-500">Max KB</span>
                  <input
                    type="number"
                    min={10}
                    placeholder="Auto"
                    disabled={disabled}
                    value={img.targetSizeKb ?? ""}
                    onChange={(e) =>
                      updateImage({
                        targetSizeKb: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs text-zinc-900 outline-none focus:border-indigo-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
                  />
                </div>
              )}
            </div>
          )}

          {/* Accordion 1: Transform & Crop */}
          <SectionAccordion
            title="Transform & Crop"
            icon={<Crop className="h-3.5 w-3.5" />}
            open={openSections.img_transform}
            onToggle={() => toggleSection("img_transform")}
            activeCount={imgTransformCount}
          >
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={disabled}
                onClick={() => updateImage({ rotate: (img.rotate + 90) % 360 })}
                className={`flex flex-1 items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                  img.rotate > 0
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                <RotateCw className="h-3.5 w-3.5" />
                {img.rotate}°
              </button>
              <button
                type="button"
                disabled={disabled}
                onClick={() =>
                  updateImage({ flipHorizontal: !img.flipHorizontal })
                }
                className={`flex flex-1 items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                  img.flipHorizontal
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                <FlipHorizontal2 className="h-3.5 w-3.5" />
                Flip H
              </button>
              <button
                type="button"
                disabled={disabled}
                onClick={() => updateImage({ flipVertical: !img.flipVertical })}
                className={`flex flex-1 items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                  img.flipVertical
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                <FlipVertical2 className="h-3.5 w-3.5" />
                Flip V
              </button>
            </div>

            <div>
              <div className="mb-1 text-[10px] font-semibold text-zinc-500">
                Center Crop Aspect
              </div>
              <div className="grid grid-cols-6 gap-1">
                {(
                  [
                    { id: null, label: "Off" },
                    { id: "square1x1", label: "1:1" },
                    { id: "landscape16x9", label: "16:9" },
                    { id: "portrait9x16", label: "9:16" },
                    { id: "standard4x3", label: "4:3" },
                    { id: "photo3x2", label: "3:2" },
                  ] as { id: AspectCrop | null; label: string }[]
                ).map((c) => (
                  <button
                    key={c.label}
                    type="button"
                    disabled={disabled}
                    onClick={() => updateImage({ cropAspect: c.id })}
                    className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                      img.cropAspect === c.id
                        ? "bg-indigo-600 text-white"
                        : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                    }`}
                  >
                    {c.label}
                  </button>
                ))}
              </div>
              {img.padAspect && (
                <label className="flex items-center justify-between pt-1 text-[10px] text-zinc-600 dark:text-zinc-400 cursor-pointer">
                  <span>Blur Pad Background</span>
                  <input
                    type="checkbox"
                    checked={Boolean(img.padBlur)}
                    disabled={disabled}
                    onChange={(e) => updateImage({ padBlur: e.target.checked })}
                    className="h-3 w-3 accent-indigo-600"
                  />
                </label>
              )}
            </div>

            {/* Flexible On-Screen Visual Image Crop */}
            <div className="rounded-lg border border-zinc-200 bg-zinc-50/70 p-2 space-y-1.5 dark:border-zinc-800 dark:bg-zinc-900/50">
              <div className="flex items-center justify-between">
                <span className="text-[10px] font-semibold text-zinc-600 dark:text-zinc-300">
                  Flexible Visual Crop (Exact Size)
                </span>
                {img.customCrop && (
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => updateImage({ customCrop: null })}
                    className="text-[10px] font-medium text-rose-500 hover:underline cursor-pointer"
                  >
                    Clear
                  </button>
                )}
              </div>
              {img.customCrop && (
                <div className="text-[10px] text-indigo-600 dark:text-indigo-400">
                  Active box: {Math.round(img.customCrop.x * 100)}%, {Math.round(img.customCrop.y * 100)}% ·{" "}
                  {Math.round(img.customCrop.width * 100)}% × {Math.round(img.customCrop.height * 100)}%
                </div>
              )}
              {onOpenVisualCrop && (
                <button
                  type="button"
                  disabled={disabled || imageCount === 0}
                  onClick={() => onOpenVisualCrop("image")}
                  className="flex w-full items-center justify-center gap-1.5 rounded-lg border border-indigo-200 bg-indigo-50/80 py-1.5 text-[11px] font-semibold text-indigo-700 transition hover:bg-indigo-100 disabled:opacity-45 dark:border-indigo-900/60 dark:bg-indigo-950/40 dark:text-indigo-300 dark:hover:bg-indigo-950/70 cursor-pointer"
                >
                  <Crop className="h-3.5 w-3.5" />
                  {img.customCrop ? "Edit Visual Crop on Screen" : "Open Visual Crop on Screen"}
                </button>
              )}
            </div>

            <div>
              <div className="mb-1 text-[10px] font-semibold text-zinc-500">
                Pad to Aspect (No-Crop)
              </div>
              <div className="grid grid-cols-6 gap-1">
                {(
                  [
                    { id: null, label: "Off" },
                    { id: "square1x1", label: "1:1" },
                    { id: "landscape16x9", label: "16:9" },
                    { id: "portrait9x16", label: "9:16" },
                    { id: "standard4x3", label: "4:3" },
                    { id: "photo3x2", label: "3:2" },
                  ] as { id: AspectCrop | null; label: string }[]
                ).map((c) => (
                  <button
                    key={c.label}
                    type="button"
                    disabled={disabled}
                    onClick={() => updateImage({ padAspect: c.id })}
                    className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                      img.padAspect === c.id
                        ? "bg-indigo-600 text-white"
                        : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                    }`}
                  >
                    {c.label}
                  </button>
                ))}
              </div>
              {img.padAspect && (
                <label className="flex items-center justify-between pt-1 text-[10px] text-zinc-600 dark:text-zinc-400 cursor-pointer">
                  <span>Blur Pad Background</span>
                  <input
                    type="checkbox"
                    checked={Boolean(img.padBlur)}
                    disabled={disabled}
                    onChange={(e) => updateImage({ padBlur: e.target.checked })}
                    className="h-3 w-3 accent-indigo-600"
                  />
                </label>
              )}
            </div>

            <div className="space-y-1.5 rounded-lg border border-zinc-200/80 bg-zinc-50/70 px-2.5 py-2 dark:border-zinc-800 dark:bg-zinc-950/40">
              <label className="flex items-center justify-between text-xs font-medium text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Auto-Trim Borders</span>
                <input
                  type="checkbox"
                  checked={img.autoTrimBorder}
                  disabled={disabled}
                  onChange={(e) =>
                    updateImage({ autoTrimBorder: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              {img.autoTrimBorder && (
                <div className="flex items-center gap-2 text-[10px] text-zinc-500">
                  <span className="w-16">Tolerance</span>
                  <input
                    type="range"
                    min={0}
                    max={64}
                    disabled={disabled}
                    value={img.autoTrimTolerance}
                    onChange={(e) =>
                      updateImage({ autoTrimTolerance: Number(e.target.value) })
                    }
                    className="flex-1 accent-indigo-600"
                  />
                  <span className="w-6 text-right">{img.autoTrimTolerance}</span>
                </div>
              )}
            </div>
          </SectionAccordion>

          {/* Accordion 2: Color & Effects */}
          <SectionAccordion
            title="Color & Effects"
            icon={<Sliders className="h-3.5 w-3.5" />}
            open={openSections.img_color}
            onToggle={() => toggleSection("img_color")}
            activeCount={imgColorCount}
          >
            <div className="grid grid-cols-3 gap-1.5">
              <button
                type="button"
                disabled={disabled}
                onClick={() => updateImage({ grayscale: !img.grayscale })}
                className={`rounded-lg border py-1.5 text-[10px] font-semibold cursor-pointer ${
                  img.grayscale
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                Grayscale
              </button>
              <button
                type="button"
                disabled={disabled}
                onClick={() => updateImage({ sharpen: !img.sharpen })}
                className={`rounded-lg border py-1.5 text-[10px] font-semibold cursor-pointer ${
                  img.sharpen
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                Sharpen
              </button>
              <button
                type="button"
                disabled={disabled}
                onClick={() => updateImage({ autoLevels: !img.autoLevels })}
                className={`rounded-lg border py-1.5 text-[10px] font-semibold cursor-pointer ${
                  img.autoLevels
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                }`}
              >
                Auto-Levels
              </button>
            </div>

            {/* Smart Solid / Auto Background Removal */}
            <div className="space-y-2 rounded-lg border border-zinc-200/80 bg-zinc-50/70 p-2.5 dark:border-zinc-800 dark:bg-zinc-900/50">
              <div className="flex items-center justify-between text-[11px] font-medium text-zinc-700 dark:text-zinc-300">
                <span>Remove Solid Background</span>
                <div className="flex items-center gap-1">
                  {(
                    [
                      { id: null, label: "Off" },
                      { id: "auto", label: "Auto" },
                      { id: "#ffffff", label: "White" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.label}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ removeBgColor: opt.id })}
                      className={`rounded px-1.5 py-0.5 text-[10px] font-semibold cursor-pointer ${
                        img.removeBgColor === opt.id
                          ? "bg-indigo-600 text-white"
                          : "bg-white text-zinc-600 hover:bg-zinc-200/70 dark:bg-zinc-800 dark:text-zinc-300"
                      }`}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>
              {img.removeBgColor && (
                <label className="flex items-center justify-between gap-2 text-[10px] text-zinc-500">
                  <span>Tolerance ({img.removeBgTolerance ?? 24})</span>
                  <input
                    type="range"
                    min={4}
                    max={90}
                    disabled={disabled}
                    value={img.removeBgTolerance ?? 24}
                    onChange={(e) =>
                      updateImage({ removeBgTolerance: Number(e.target.value) })
                    }
                    className="w-28 accent-indigo-600"
                  />
                </label>
              )}
              <div className="flex items-center justify-between gap-2 pt-1 border-t border-zinc-200/70 dark:border-zinc-800/70">
                <span className="text-[10px] font-medium text-zinc-600 dark:text-zinc-400">
                  Green Screen BG
                </span>
                <div className="flex items-center gap-1 min-w-0">
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={onPickReplaceBgImage}
                    title={img.replaceBgImage ?? "Pick background replacement photo"}
                    className="max-w-[140px] truncate rounded border border-zinc-200 bg-white px-2 py-0.5 text-[10px] font-medium text-zinc-700 hover:border-indigo-400 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200 cursor-pointer"
                  >
                    {img.replaceBgImage
                      ? img.replaceBgImage.split(/[\\/]/).pop()
                      : "Replace BG Photo..."}
                  </button>
                  {img.replaceBgImage && (
                    <button
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ replaceBgImage: null })}
                      title="Clear replacement background"
                      className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-700 dark:hover:bg-zinc-700 dark:hover:text-zinc-200 cursor-pointer"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  )}
                </div>
              </div>
            </div>

            <div>
              <div className="mb-1 text-[10px] font-semibold text-zinc-500">
                Duotone Grading
              </div>
              <div className="mb-2.5 grid grid-cols-5 gap-1">
                {(
                  [
                    { label: "Off", pair: null },
                    { label: "Indigo", pair: ["#1e1b4b", "#c084fc"] as [string, string] },
                    { label: "Sunset", pair: ["#431407", "#fb923c"] as [string, string] },
                    { label: "Mint", pair: ["#064e3b", "#6ee7b7"] as [string, string] },
                    { label: "Cyber", pair: ["#0f172a", "#38bdf8"] as [string, string] },
                  ] as const
                ).map((d) => {
                  const isActive =
                    (d.pair === null && !img.duotone) ||
                    (d.pair !== null &&
                      img.duotone?.[0] === d.pair[0] &&
                      img.duotone?.[1] === d.pair[1]);
                  return (
                    <button
                      key={d.label}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ duotone: d.pair })}
                      className={`rounded-md py-1 text-[10px] font-semibold transition cursor-pointer ${
                        isActive
                          ? "bg-indigo-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-600 hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                      }`}
                    >
                      {d.label}
                    </button>
                  );
                })}
              </div>

              <div className="mb-1 text-[10px] font-semibold text-zinc-500">
                Split-Toning (Shadows / Highlights)
              </div>
              <div className="mb-2.5 grid grid-cols-5 gap-1">
                {(
                  [
                    { label: "Off", val: null },
                    { label: "Teal/Org", val: ["#0ea5e9", "#f59e0b", 0.55] as [string, string, number] },
                    { label: "Indigo", val: ["#312e81", "#fbbf24", 0.5] as [string, string, number] },
                    { label: "Rose/Mnt", val: ["#be123c", "#34d399", 0.5] as [string, string, number] },
                    { label: "Cyber", val: ["#0284c7", "#ec4899", 0.6] as [string, string, number] },
                  ] as const
                ).map((st) => {
                  const isActive =
                    (st.val === null && !img.splitTone) ||
                    (st.val !== null &&
                      img.splitTone?.[0] === st.val[0] &&
                      img.splitTone?.[1] === st.val[1]);
                  return (
                    <button
                      key={st.label}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ splitTone: st.val })}
                      className={`rounded-md py-1 text-[10px] font-semibold transition cursor-pointer ${
                        isActive
                          ? "bg-indigo-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-600 hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                      }`}
                    >
                      {st.label}
                    </button>
                  );
                })}
              </div>

              <FilterGallery
                activeFilter={img.filterPreset}
                intensity={img.filterIntensity ?? 1}
                lutPath={img.lutPath}
                previewImagePath={previewImagePath}
                disabled={disabled}
                onSelect={(filterPreset) => updateImage({ filterPreset })}
                onChangeIntensity={(filterIntensity) =>
                  updateImage({ filterIntensity })
                }
                onPickLut={onPickImageLut}
                onClearLut={() => updateImage({ lutPath: null })}
              />
            </div>

            <div className="space-y-1.5">
              {[
                { label: "Brightness", min: -50, max: 50, step: 1, val: img.brightness, set: (v: number) => updateImage({ brightness: v }), disp: `${img.brightness}` },
                { label: "Contrast", min: -50, max: 50, step: 1, val: img.contrast, set: (v: number) => updateImage({ contrast: v }), disp: `${img.contrast}` },
                { label: "Saturation", min: -100, max: 100, step: 1, val: img.saturation, set: (v: number) => updateImage({ saturation: v }), disp: `${img.saturation}` },
                { label: "Temp", min: -100, max: 100, step: 1, val: img.temperature ?? 0, set: (v: number) => updateImage({ temperature: v }), disp: `${img.temperature ?? 0}` },
                { label: "Tint", min: -100, max: 100, step: 1, val: img.tint ?? 0, set: (v: number) => updateImage({ tint: v }), disp: `${img.tint ?? 0}` },
                { label: "Exposure", min: -2, max: 2, step: 0.1, val: img.exposure ?? 0, set: (v: number) => updateImage({ exposure: v }), disp: `${(img.exposure ?? 0) > 0 ? "+" : ""}${(img.exposure ?? 0).toFixed(1)}` },
                { label: "Shadows", min: -100, max: 100, step: 1, val: img.shadows ?? 0, set: (v: number) => updateImage({ shadows: v }), disp: `${img.shadows ?? 0}` },
                { label: "Highlights", min: -100, max: 100, step: 1, val: img.highlights ?? 0, set: (v: number) => updateImage({ highlights: v }), disp: `${img.highlights ?? 0}` },
                { label: "Clarity", min: -100, max: 100, step: 1, val: img.clarity ?? 0, set: (v: number) => updateImage({ clarity: v }), disp: `${img.clarity ?? 0}` },
                { label: "Hue", min: -180, max: 180, step: 1, val: img.hueShift ?? 0, set: (v: number) => updateImage({ hueShift: v }), disp: `${img.hueShift ?? 0}°` },
                { label: "Film Grain", min: 0, max: 100, step: 1, val: Math.round((img.grainStrength ?? 0) * 100), set: (v: number) => updateImage({ grainStrength: v / 100 }), disp: `${Math.round((img.grainStrength ?? 0) * 100)}%` },
                { label: "Halation", min: 0, max: 100, step: 1, val: Math.round((img.halationStrength ?? 0) * 100), set: (v: number) => updateImage({ halationStrength: v / 100 }), disp: `${Math.round((img.halationStrength ?? 0) * 100)}%` },
                { label: "Chromatic", min: 0, max: 12, step: 1, val: img.chromaticAberrationPx ?? 0, set: (v: number) => updateImage({ chromaticAberrationPx: v }), disp: `${img.chromaticAberrationPx ?? 0}px` },
                { label: "Dehaze", min: 0, max: 100, step: 1, val: Math.round(img.dehaze ?? 0), set: (v: number) => updateImage({ dehaze: v }), disp: `${Math.round(img.dehaze ?? 0)}` },
                { label: "Horizon", min: -45, max: 45, step: 0.5, val: img.fineRotateDeg ?? 0, set: (v: number) => updateImage({ fineRotateDeg: v }), disp: `${img.fineRotateDeg ?? 0}°` },
                { label: "Tilt-Shift", min: 0, max: 100, step: 1, val: Math.round((img.tiltShift ?? 0) * 100), set: (v: number) => updateImage({ tiltShift: v / 100 }), disp: `${Math.round((img.tiltShift ?? 0) * 100)}%` },
                { label: "Posterize", min: 0, max: 16, step: 1, val: img.posterizeLevels ?? 0, set: (v: number) => updateImage({ posterizeLevels: v === 1 ? 2 : v }), disp: (img.posterizeLevels ?? 0) >= 2 ? `${img.posterizeLevels}` : "Off" },
                { label: "Orton Glow", min: 0, max: 100, step: 1, val: Math.round((img.ortonGlow ?? 0) * 100), set: (v: number) => updateImage({ ortonGlow: v / 100 }), disp: `${Math.round((img.ortonGlow ?? 0) * 100)}%` },
                { label: "Ink Sketch", min: 0, max: 100, step: 1, val: Math.round((img.sketchStrength ?? 0) * 100), set: (v: number) => updateImage({ sketchStrength: v / 100 }), disp: `${Math.round((img.sketchStrength ?? 0) * 100)}%` },
                { label: "Halftone", min: 0, max: 24, step: 2, val: img.halftoneDotPx ?? 0, set: (v: number) => updateImage({ halftoneDotPx: v === 2 ? 4 : v }), disp: (img.halftoneDotPx ?? 0) >= 4 ? `${img.halftoneDotPx}px` : "Off" },
                { label: "Zoom Blur", min: 0, max: 100, step: 1, val: Math.round((img.radialBlur ?? 0) * 100), set: (v: number) => updateImage({ radialBlur: v / 100 }), disp: `${Math.round((img.radialBlur ?? 0) * 100)}%` },
                { label: "Solarize", min: 0, max: 224, step: 8, val: img.solarizeThreshold ?? 0, set: (v: number) => updateImage({ solarizeThreshold: v > 0 && v < 32 ? 32 : v }), disp: (img.solarizeThreshold ?? 0) >= 32 ? `${img.solarizeThreshold}` : "Off" },
                { label: "Emboss", min: 0, max: 100, step: 1, val: Math.round((img.embossStrength ?? 0) * 100), set: (v: number) => updateImage({ embossStrength: v / 100 }), disp: `${Math.round((img.embossStrength ?? 0) * 100)}%` },
                { label: "Oil Paint", min: 0, max: 6, step: 1, val: img.oilPaintRadius ?? 0, set: (v: number) => updateImage({ oilPaintRadius: v }), disp: (img.oilPaintRadius ?? 0) === 0 ? "Off" : `${img.oilPaintRadius}px` },
                { label: "Thermal", min: 0, max: 100, step: 1, val: Math.round((img.thermalStrength ?? 0) * 100), set: (v: number) => updateImage({ thermalStrength: v / 100 }), disp: `${Math.round((img.thermalStrength ?? 0) * 100)}%` },
                { label: "Retro Dither", min: 0, max: 16, step: 1, val: img.ditherLevels ?? 0, set: (v: number) => updateImage({ ditherLevels: v === 1 ? 2 : v }), disp: (img.ditherLevels ?? 0) < 2 ? "Off" : `${img.ditherLevels} lvl` },
                { label: "Cyanotype", min: 0, max: 100, step: 1, val: Math.round((img.cyanotypeStrength ?? 0) * 100), set: (v: number) => updateImage({ cyanotypeStrength: v / 100 }), disp: `${Math.round((img.cyanotypeStrength ?? 0) * 100)}%` },
                { label: "3D Anaglyph", min: 0, max: 24, step: 1, val: img.anaglyphPx ?? 0, set: (v: number) => updateImage({ anaglyphPx: v === 1 ? 2 : v }), disp: (img.anaglyphPx ?? 0) < 2 ? "Off" : `${img.anaglyphPx}px` },
                { label: "Neon Edges", min: 0, max: 100, step: 1, val: Math.round((img.neonEdges ?? 0) * 100), set: (v: number) => updateImage({ neonEdges: v / 100 }), disp: `${Math.round((img.neonEdges ?? 0) * 100)}%` },
                { label: "Stencil Cutout", min: 0, max: 224, step: 8, val: img.stencilThreshold ?? 0, set: (v: number) => updateImage({ stencilThreshold: v > 0 && v < 32 ? 32 : v }), disp: (img.stencilThreshold ?? 0) < 32 ? "Off" : `${img.stencilThreshold}` },
                { label: "CRT Scanlines", min: 0, max: 100, step: 5, val: Math.round((img.scanlines ?? 0) * 100), set: (v: number) => updateImage({ scanlines: v / 100 }), disp: `${Math.round((img.scanlines ?? 0) * 100)}%` },
                { label: "Light Leak", min: 0, max: 100, step: 5, val: Math.round((img.lightLeak ?? 0) * 100), set: (v: number) => updateImage({ lightLeak: v / 100 }), disp: `${Math.round((img.lightLeak ?? 0) * 100)}%` },
                { label: "Lens Warp", min: -100, max: 100, step: 5, val: Math.round((img.lensDistortion ?? 0) * 100), set: (v: number) => updateImage({ lensDistortion: v / 100 }), disp: `${Math.round((img.lensDistortion ?? 0) * 100)}%` },
                { label: "Reflection", min: 0, max: 50, step: 5, val: img.reflectionPercent ?? 0, set: (v: number) => updateImage({ reflectionPercent: v }), disp: (img.reflectionPercent ?? 0) < 5 ? "Off" : `${img.reflectionPercent}%` },
                { label: "Bloom", min: 0, max: 100, step: 5, val: Math.round((img.bloomStrength ?? 0) * 100), set: (v: number) => updateImage({ bloomStrength: v / 100 }), disp: `${Math.round((img.bloomStrength ?? 0) * 100)}%` },
                { label: "Pro-Mist", min: 0, max: 100, step: 5, val: Math.round((img.mistStrength ?? 0) * 100), set: (v: number) => updateImage({ mistStrength: v / 100 }), disp: `${Math.round((img.mistStrength ?? 0) * 100)}%` },
                { label: "Detail Boost", min: 0, max: 100, step: 5, val: Math.round((img.detailEnhance ?? 0) * 100), set: (v: number) => updateImage({ detailEnhance: v / 100 }), disp: `${Math.round((img.detailEnhance ?? 0) * 100)}%` },
                { label: "3D Tilt", min: -100, max: 100, step: 5, val: Math.round((img.perspectiveTilt ?? 0) * 100), set: (v: number) => updateImage({ perspectiveTilt: v / 100 }), disp: `${Math.round((img.perspectiveTilt ?? 0) * 100)}%` },
                { label: "Blur", min: 0, max: 20, step: 0.5, val: img.blurSigma, set: (v: number) => updateImage({ blurSigma: v }), disp: `${img.blurSigma}` },
                { label: "Pixelate", min: 0, max: 32, step: 2, val: img.pixelateBlock, set: (v: number) => updateImage({ pixelateBlock: v }), disp: `${img.pixelateBlock}` },
                { label: "Vignette", min: 0, max: 100, step: 1, val: Math.round(img.vignetteStrength * 100), set: (v: number) => updateImage({ vignetteStrength: v / 100 }), disp: `${Math.round(img.vignetteStrength * 100)}%` },
              ].map((s) => (
                <div key={s.label} className="flex items-center gap-2 text-[10px] text-zinc-500">
                  <span className="w-16">{s.label}</span>
                  <input
                    type="range"
                    min={s.min}
                    max={s.max}
                    step={s.step}
                    disabled={disabled}
                    value={s.val}
                    onChange={(e) => s.set(Number(e.target.value))}
                    className="flex-1 accent-indigo-600"
                  />
                  <span className="w-8 text-right">{s.disp}</span>
                </div>
              ))}
              <label className="flex items-center justify-between pt-1 text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Auto White Balance (Gray-World)</span>
                <input
                  type="checkbox"
                  checked={Boolean(img.autoWhiteBalance)}
                  disabled={disabled}
                  onChange={(e) =>
                    updateImage({ autoWhiteBalance: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between pt-1 text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>4-Way Kaleidoscope Mirror</span>
                <input
                  type="checkbox"
                  checked={Boolean(img.kaleidoscope)}
                  disabled={disabled}
                  onChange={(e) =>
                    updateImage({ kaleidoscope: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between gap-2 pt-1 text-[11px] text-zinc-700 dark:text-zinc-300">
                <span>Channel Swap / IR</span>
                <select
                  value={img.channelSwap ?? "none"}
                  disabled={disabled}
                  onChange={(e) =>
                    updateImage({
                      channelSwap: e.target.value as "none" | "rbg" | "grb" | "bgr" | "infrared",
                    })
                  }
                  className="rounded-lg border border-zinc-200 bg-white px-2 py-0.5 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                >
                  <option value="none">Normal (RGB)</option>
                  <option value="infrared">Infrared Aerochrome</option>
                  <option value="rbg">Swap RBG</option>
                  <option value="grb">Swap GRB</option>
                  <option value="bgr">Swap BGR</option>
                </select>
              </label>
              <div className="space-y-1 pt-1">
                <span className="text-[10px] font-medium text-zinc-500">Corner QR Overlay</span>
                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    placeholder="https://... (stamps scannable QR)"
                    disabled={disabled}
                    value={img.qrOverlay?.content ?? ""}
                    onChange={(e) => {
                      const val = e.target.value;
                      updateImage({
                        qrOverlay: val.trim()
                          ? {
                              content: val,
                              position: img.qrOverlay?.position ?? "bottom_right",
                              scalePercent: img.qrOverlay?.scalePercent ?? 16,
                              marginPx: img.qrOverlay?.marginPx ?? 24,
                              darkHex: img.qrOverlay?.darkHex ?? "#111827",
                              lightHex: img.qrOverlay?.lightHex ?? "#ffffff",
                              frameLabel: img.qrOverlay?.frameLabel ?? null,
                            }
                          : null,
                      });
                    }}
                    className="flex-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                  />
                  {img.qrOverlay?.content.trim() && (
                    <select
                      value={img.qrOverlay.position}
                      disabled={disabled}
                      onChange={(e) =>
                        updateImage({
                          qrOverlay: img.qrOverlay
                            ? { ...img.qrOverlay, position: e.target.value as WatermarkPosition }
                            : null,
                        })
                      }
                      className="rounded-lg border border-zinc-200 bg-white px-1.5 py-1 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                    >
                      <option value="bottom_right">BR</option>
                      <option value="bottom_left">BL</option>
                      <option value="top_right">TR</option>
                      <option value="top_left">TL</option>
                    </select>
                  )}
                </div>
              </div>
              <div className="space-y-1 pt-1">
                <div className="flex items-center justify-between text-[10px] text-zinc-500">
                  <span>Color Splash</span>
                  <span>
                    {img.colorSplashHue != null
                      ? `${Math.round(img.colorSplashHue)}°`
                      : "Off"}
                  </span>
                </div>
                <div className="grid grid-cols-7 gap-1">
                  {[
                    { label: "Off", hue: null, bg: undefined },
                    { label: "R", hue: 0, bg: "#ef4444" },
                    { label: "Y", hue: 45, bg: "#eab308" },
                    { label: "G", hue: 120, bg: "#22c55e" },
                    { label: "C", hue: 190, bg: "#06b6d4" },
                    { label: "B", hue: 225, bg: "#3b82f6" },
                    { label: "M", hue: 315, bg: "#d946ef" },
                  ].map((opt) => (
                    <button
                      key={opt.label}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ colorSplashHue: opt.hue })}
                      className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                        img.colorSplashHue === opt.hue
                          ? "ring-2 ring-indigo-500 bg-indigo-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                      }`}
                      style={
                        opt.bg && img.colorSplashHue !== opt.hue
                          ? { backgroundColor: opt.bg, color: "#ffffff", borderColor: "transparent" }
                          : undefined
                      }
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
                {img.colorSplashHue != null && (
                  <div className="flex items-center gap-2 text-[10px] text-zinc-500">
                    <span className="w-16">Hue Tol.</span>
                    <input
                      type="range"
                      min={5}
                      max={90}
                      step={1}
                      disabled={disabled}
                      value={img.colorSplashTolerance ?? 28}
                      onChange={(e) =>
                        updateImage({ colorSplashTolerance: Number(e.target.value) })
                      }
                      className="flex-1 accent-indigo-600"
                    />
                    <span className="w-8 text-right">
                      {img.colorSplashTolerance ?? 28}°
                    </span>
                  </div>
                )}
              </div>
            </div>

            {(img.format === "jpg" || img.format === "bmp") && (
              <div className="flex items-center justify-between pt-1 text-xs">
                <span className="text-zinc-600 dark:text-zinc-400">
                  Transparency Fill
                </span>
                <div className="flex items-center gap-1.5">
                  {["#ffffff", "#000000"].map((hex) => (
                    <button
                      key={hex}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ backgroundHex: hex })}
                      className={`h-5 w-5 rounded-md border cursor-pointer ${
                        img.backgroundHex === hex
                          ? "ring-2 ring-indigo-500"
                          : "border-zinc-300 dark:border-zinc-700"
                      }`}
                      style={{ backgroundColor: hex }}
                    />
                  ))}
                  <input
                    type="color"
                    disabled={disabled}
                    value={img.backgroundHex ?? "#ffffff"}
                    onChange={(e) =>
                      updateImage({ backgroundHex: e.target.value })
                    }
                    className="h-5 w-6 cursor-pointer rounded border-0 bg-transparent p-0"
                  />
                </div>
              </div>
            )}
          </SectionAccordion>

          {/* Accordion 3: Beautify & Frame */}
          <SectionAccordion
            title="Beautify & Frame"
            icon={<Frame className="h-3.5 w-3.5" />}
            open={openSections.img_frame}
            onToggle={() => toggleSection("img_frame")}
            activeCount={imgFrameCount}
          >
            <div className="space-y-1">
              <div className="text-[10px] font-medium text-zinc-500">Mockup Frame Style</div>
              <div className="grid grid-cols-5 gap-1">
                {(
                  [
                    { id: "plain", label: "Plain" },
                    { id: "browser_light", label: "Browser L" },
                    { id: "browser_dark", label: "Browser D" },
                    { id: "polaroid", label: "Polaroid" },
                    { id: "film_strip", label: "35mm" },
                  ] as { id: FrameStyle; label: string }[]
                ).map((st) => (
                  <button
                    key={st.id}
                    type="button"
                    disabled={disabled}
                    onClick={() => updateImage({ frameStyle: st.id })}
                    className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                      (img.frameStyle ?? "plain") === st.id
                        ? "bg-indigo-600 text-white"
                        : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                    }`}
                  >
                    {st.label}
                  </button>
                ))}
              </div>
              {img.padAspect && (
                <label className="flex items-center justify-between pt-1 text-[10px] text-zinc-600 dark:text-zinc-400 cursor-pointer">
                  <span>Blur Pad Background</span>
                  <input
                    type="checkbox"
                    checked={Boolean(img.padBlur)}
                    disabled={disabled}
                    onChange={(e) => updateImage({ padBlur: e.target.checked })}
                    className="h-3 w-3 accent-indigo-600"
                  />
                </label>
              )}
            </div>
            <div className="flex items-center gap-2 text-[10px] text-zinc-500">
              <span className="w-20">Corners</span>
              <input
                type="range"
                min={0}
                max={50}
                disabled={disabled}
                value={img.cornerRadiusPercent}
                onChange={(e) =>
                  updateImage({ cornerRadiusPercent: Number(e.target.value) })
                }
                className="flex-1 accent-indigo-600"
              />
              <span className="w-8 text-right">{img.cornerRadiusPercent}%</span>
            </div>
            <div className="flex items-center gap-2 text-[10px] text-zinc-500">
              <span className="w-20">Gallery Mat</span>
              <input
                type="range"
                min={0}
                max={200}
                step={4}
                disabled={disabled}
                value={img.borderPx ?? 0}
                onChange={(e) =>
                  updateImage({ borderPx: Number(e.target.value) })
                }
                className="flex-1 accent-indigo-600"
              />
              <input
                type="color"
                disabled={disabled}
                title="Gallery border color"
                value={img.borderHex ?? "#ffffff"}
                onChange={(e) => updateImage({ borderHex: e.target.value })}
                className="h-4 w-5 cursor-pointer rounded border-0 bg-transparent p-0"
              />
              <span className="w-8 text-right">{img.borderPx ?? 0}px</span>
            </div>
            <div className="flex items-center gap-2 text-[10px] text-zinc-500">
              <span className="w-20">Frame Pad</span>
              <input
                type="range"
                min={0}
                max={80}
                step={4}
                disabled={disabled}
                value={img.framePaddingPx}
                onChange={(e) =>
                  updateImage({ framePaddingPx: Number(e.target.value) })
                }
                className="flex-1 accent-indigo-600"
              />
              <span className="w-8 text-right">{img.framePaddingPx}px</span>
            </div>
            <div className="space-y-1">
              <label className="block text-[10px] font-medium text-zinc-500">
                Caption Footer Bar (optional)
              </label>
              <input
                type="text"
                disabled={disabled}
                value={img.captionText ?? ""}
                onChange={(e) =>
                  updateImage({ captionText: e.target.value || null })
                }
                placeholder="e.g. Figure 1: Architecture Overview"
                className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-[11px] text-zinc-800 outline-none focus:border-indigo-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200"
              />
            </div>
            {img.framePaddingPx > 0 && (
              <div className="space-y-2">
                <div className="grid grid-cols-6 gap-1">
                  {(
                    [
                      { id: "none", label: "Solid", cls: "bg-zinc-300 dark:bg-zinc-700" },
                      { id: "indigo", label: "Indigo", cls: "bg-gradient-to-br from-indigo-500 to-purple-600" },
                      { id: "sunset", label: "Sunset", cls: "bg-gradient-to-br from-orange-500 to-pink-500" },
                      { id: "ocean", label: "Ocean", cls: "bg-gradient-to-br from-cyan-500 to-blue-500" },
                      { id: "emerald", label: "Mint", cls: "bg-gradient-to-br from-emerald-500 to-teal-500" },
                      { id: "midnight", label: "Night", cls: "bg-gradient-to-br from-slate-900 to-indigo-900" },
                    ] as { id: FrameGradient; label: string; cls: string }[]
                  ).map((g) => (
                    <button
                      key={g.id}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateImage({ frameGradient: g.id })}
                      title={g.label}
                      className={`h-5 rounded-md ${g.cls} cursor-pointer ${
                        img.frameGradient === g.id
                          ? "ring-2 ring-indigo-500 ring-offset-1 dark:ring-offset-zinc-900"
                          : "opacity-75 hover:opacity-100"
                      }`}
                    />
                  ))}
                </div>
                <label className="flex items-center gap-2 text-[11px] text-zinc-600 dark:text-zinc-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={img.dropShadow}
                    disabled={disabled}
                    onChange={(e) =>
                      updateImage({ dropShadow: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-indigo-600"
                  />
                  Soft drop shadow
                </label>
              </div>
            )}
          </SectionAccordion>

          {/* Accordion 4: Watermark */}
          <SectionAccordion
            title="Watermark"
            icon={<Stamp className="h-3.5 w-3.5" />}
            open={openSections.img_watermark}
            onToggle={() => toggleSection("img_watermark")}
            activeCount={imgWatermarkCount}
          >
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={disabled}
                onClick={onPickWatermark}
                className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-left text-xs text-zinc-700 transition hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300 cursor-pointer"
              >
                <ImageIcon className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
                <span className="truncate">
                  {img.watermark
                    ? img.watermark.imagePath.split(/[\\/]/).pop()
                    : "Add PNG / SVG logo watermark..."}
                </span>
              </button>
              {img.watermark && (
                <button
                  type="button"
                  disabled={disabled}
                  onClick={() => updateImage({ watermark: null })}
                  className="rounded-lg p-1.5 text-zinc-400 hover:text-red-500 cursor-pointer"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              )}
            </div>
            {img.watermark && (
              <WatermarkControls
                position={img.watermark.position}
                sizePercent={img.watermark.scalePercent}
                sizeLabel="Size"
                sizeMin={3}
                sizeMax={80}
                opacity={img.watermark.opacity}
                marginPx={img.watermark.marginPx}
                customX={img.watermark.customX}
                customY={img.watermark.customY}
                disabled={disabled}
                onChange={(patch) =>
                  updateImage({
                    watermark: {
                      ...img.watermark!,
                      ...(patch.position !== undefined ? { position: patch.position } : {}),
                      ...(patch.sizePercent !== undefined ? { scalePercent: patch.sizePercent } : {}),
                      ...(patch.opacity !== undefined ? { opacity: patch.opacity } : {}),
                      ...(patch.marginPx !== undefined ? { marginPx: patch.marginPx } : {}),
                      ...(patch.customX !== undefined ? { customX: patch.customX } : {}),
                      ...(patch.customY !== undefined ? { customY: patch.customY } : {}),
                    },
                  })
                }
              />
            )}

            <input
              type="text"
              placeholder="Or add text watermark (e.g. © 2026 Wandel)..."
              disabled={disabled}
              value={img.textWatermark?.text ?? ""}
              onChange={(e) => {
                const val = e.target.value;
                if (!val) {
                  updateImage({ textWatermark: null });
                } else {
                  updateImage({
                    textWatermark: {
                      text: val,
                      fontSizePercent: img.textWatermark?.fontSizePercent ?? 4.5,
                      color: img.textWatermark?.color ?? "#ffffff",
                      opacity: img.textWatermark?.opacity ?? 0.75,
                      marginPx: img.textWatermark?.marginPx ?? 24,
                      position: img.textWatermark?.position ?? "bottom_right",
                      tiled: img.textWatermark?.tiled ?? false,
                      customX: img.textWatermark?.customX ?? null,
                      customY: img.textWatermark?.customY ?? null,
                    },
                  });
                }
              }}
              className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs text-zinc-900 outline-none focus:border-indigo-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
            />
            {img.textWatermark && (
              <div className="space-y-2">
                <WatermarkControls
                  position={img.textWatermark.position}
                  sizePercent={img.textWatermark.fontSizePercent}
                  sizeLabel="Text Size"
                  sizeMin={1.5}
                  sizeMax={20}
                  sizeStep={0.5}
                  opacity={img.textWatermark.opacity}
                  marginPx={img.textWatermark.marginPx}
                  customX={img.textWatermark.customX}
                  customY={img.textWatermark.customY}
                  color={img.textWatermark.color}
                  hidePosition={Boolean(img.textWatermark.tiled)}
                  disabled={disabled}
                  onChange={(patch) =>
                    updateImage({
                      textWatermark: {
                        ...img.textWatermark!,
                        ...(patch.position !== undefined ? { position: patch.position } : {}),
                        ...(patch.sizePercent !== undefined ? { fontSizePercent: patch.sizePercent } : {}),
                        ...(patch.opacity !== undefined ? { opacity: patch.opacity } : {}),
                        ...(patch.marginPx !== undefined ? { marginPx: patch.marginPx } : {}),
                        ...(patch.customX !== undefined ? { customX: patch.customX } : {}),
                        ...(patch.customY !== undefined ? { customY: patch.customY } : {}),
                        ...(patch.color !== undefined ? { color: patch.color } : {}),
                      },
                    })
                  }
                />
                <label className="flex items-center gap-2 text-[11px] text-zinc-600 dark:text-zinc-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={Boolean(img.textWatermark.tiled)}
                    disabled={disabled}
                    onChange={(e) =>
                      updateImage({
                        textWatermark: {
                          ...img.textWatermark!,
                          tiled: e.target.checked,
                        },
                      })
                    }
                    className="h-3.5 w-3.5 accent-indigo-600"
                  />
                  Tile watermark diagonally across entire image
                </label>
              </div>
            )}
          </SectionAccordion>
        </div>
      ) : (
        <div className="space-y-3">
          {/* Video Format */}
          <div>
            <label className="mb-1.5 block text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Video Format
            </label>
            <div className="grid grid-cols-2 gap-1.5">
              {VIDEO_OUTPUT_FORMATS.map((fmt) => {
                const selected =
                  vid.target.kind === "video" && vid.target.format === fmt.value;
                return (
                  <button
                    key={fmt.value}
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({
                        target: { kind: "video", format: fmt.value as VideoFormat },
                      })
                    }
                    className={`rounded-lg px-2 py-1.5 text-[11px] font-semibold transition cursor-pointer disabled:opacity-50 ${
                      selected
                        ? "bg-indigo-600 text-white shadow-sm"
                        : "border border-zinc-200 bg-white text-zinc-700 hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    {fmt.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Extract Audio */}
          <div>
            <label className="mb-1.5 block text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Extract / Convert Audio
            </label>
            <div className="grid grid-cols-3 gap-1.5">
              {AUDIO_OUTPUT_FORMATS.map((fmt) => {
                const selected =
                  vid.target.kind === "audio" && vid.target.format === fmt.value;
                return (
                  <button
                    key={fmt.value}
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({
                        target: { kind: "audio", format: fmt.value as AudioFormat },
                      })
                    }
                    className={`rounded-lg px-2 py-1.5 text-[11px] font-semibold transition cursor-pointer disabled:opacity-50 ${
                      selected
                        ? "bg-violet-600 text-white shadow-sm"
                        : "border border-zinc-200 bg-white text-zinc-700 hover:border-violet-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    {fmt.value.toUpperCase()}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Quality + Fast Remux + GPU */}
          {vid.target.kind === "video" && (
            <div className="space-y-2 rounded-xl border border-zinc-200/80 bg-white/70 p-3 dark:border-zinc-800/80 dark:bg-zinc-900/40">
              <div className="flex items-center justify-between text-xs">
                <span className="font-medium text-zinc-600 dark:text-zinc-400">
                  Video Quality
                </span>
                <span className="font-semibold text-indigo-600 dark:text-indigo-400">
                  {vid.remuxOnly ? "Lossless Copy" : `${vid.quality}%`}
                </span>
              </div>
              <input
                type="range"
                min={10}
                max={100}
                value={vid.quality}
                disabled={disabled || vid.remuxOnly}
                onChange={(e) => updateVideo({ quality: Number(e.target.value) })}
                className="w-full accent-indigo-600 disabled:opacity-40"
              />
              <label className="flex items-center justify-between pt-0.5 text-[11px] font-medium text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Fast Remux (No Re-encode)</span>
                <input
                  type="checkbox"
                  checked={vid.remuxOnly}
                  disabled={disabled}
                  onChange={(e) => updateVideo({ remuxOnly: e.target.checked })}
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-[11px] font-medium text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span className="flex items-center gap-1">
                  <Zap className="h-3 w-3 text-amber-500" />
                  GPU ({hardware?.gpuBackendName ?? "Auto"})
                </span>
                <input
                  type="checkbox"
                  checked={vid.useHardwareAccel}
                  disabled={disabled || vid.remuxOnly}
                  onChange={(e) =>
                    updateVideo({ useHardwareAccel: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
            </div>
          )}

          {/* Video Accordion 1: Trim, Speed & Loop */}
          {vid.target.kind === "video" && (
            <SectionAccordion
              title="Trim, Speed & Loop"
              icon={<Scissors className="h-3.5 w-3.5" />}
              open={openSections.vid_trim}
              onToggle={() => toggleSection("vid_trim")}
              activeCount={vidTrimCount}
            >
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block text-[10px] text-zinc-500">
                    Trim Start (s)
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    placeholder="0"
                    disabled={disabled}
                    value={vid.trimStartSecs ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        trimStartSecs: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[10px] text-zinc-500">
                    Trim End (s)
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    placeholder="Full"
                    disabled={disabled}
                    value={vid.trimEndSecs ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        trimEndSecs: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[10px] text-zinc-500">
                    Max Size (MB)
                  </label>
                  <input
                    type="number"
                    min={0.5}
                    step={0.5}
                    placeholder="Auto"
                    disabled={disabled}
                    value={vid.targetSizeMb ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        targetSizeMb: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[10px] text-zinc-500">
                    Max FPS
                  </label>
                  <input
                    type="number"
                    min={5}
                    max={120}
                    placeholder="Original"
                    disabled={disabled}
                    value={vid.maxFps ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        maxFps: e.target.value ? Number(e.target.value) : null,
                      })
                    }
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                </div>
              </div>

              <div className="grid grid-cols-3 gap-1">
                {(
                  [
                    { id: "normal", label: "Normal" },
                    { id: "reverse", label: "Reverse" },
                    { id: "boomerang", label: "Boomerang" },
                  ] as { id: VideoPlaybackMode; label: string }[]
                ).map((pm) => (
                  <button
                    key={pm.id}
                    type="button"
                    disabled={disabled}
                    onClick={() => updateVideo({ playbackMode: pm.id })}
                    className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                      vid.playbackMode === pm.id
                        ? "bg-indigo-600 text-white"
                        : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                    }`}
                  >
                    {pm.label}
                  </button>
                ))}
              </div>

              <div className="grid grid-cols-5 gap-1">
                {[0.5, 1, 1.5, 2, 4].map((sp) => (
                  <button
                    key={sp}
                    type="button"
                    disabled={disabled}
                    onClick={() => updateVideo({ speed: sp })}
                    className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                      vid.speed === sp
                        ? "bg-indigo-600 text-white"
                        : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                    }`}
                  >
                    {sp}×
                  </button>
                ))}
              </div>

              <div className="flex items-center gap-1.5">
                <span className="text-[10px] text-zinc-500">Loop</span>
                <div className="grid flex-1 grid-cols-4 gap-1">
                  {[1, 2, 3, 5].map((lc) => (
                    <button
                      key={lc}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateVideo({ loopCount: lc })}
                      className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                        (vid.loopCount ?? 1) === lc
                          ? "bg-indigo-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                      }`}
                    >
                      {lc}x
                    </button>
                  ))}
                </div>
              </div>
            </SectionAccordion>
          )}

          {/* Video Accordion 2: Reframe & Restore */}
          {vid.target.kind === "video" &&
            vid.target.format !== "gif" &&
            vid.target.format !== "animated_webp" && (
              <SectionAccordion
                title="Reframe & Restore"
                icon={<Wand2 className="h-3.5 w-3.5" />}
                open={openSections.vid_reframe}
                onToggle={() => toggleSection("vid_reframe")}
                activeCount={vidReframeCount}
              >
                <div>
                  <div className="mb-1 text-[10px] font-semibold text-zinc-500">
                    Blur-Pad Aspect Reframe
                  </div>
                  <div className="grid grid-cols-5 gap-1">
                    {(
                      [
                        { id: "none", label: "Off" },
                        { id: "portrait9x16", label: "9:16" },
                        { id: "portrait4x5", label: "4:5" },
                        { id: "square1x1", label: "1:1" },
                        { id: "landscape16x9", label: "16:9" },
                      ] as { id: VideoAspectReframe; label: string }[]
                    ).map((rf) => (
                      <button
                        key={rf.id}
                        type="button"
                        disabled={disabled}
                        onClick={() => updateVideo({ aspectReframe: rf.id })}
                        className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                          vid.aspectReframe === rf.id
                            ? "bg-indigo-600 text-white"
                            : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                        }`}
                      >
                        {rf.label}
                      </button>
                    ))}
                  </div>
                  {vid.aspectReframe !== "none" && (
                    <div className="mt-1.5 grid grid-cols-2 gap-1">
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={() => updateVideo({ reframeCrop: false })}
                        className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                          !vid.reframeCrop
                            ? "bg-indigo-600 text-white"
                            : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                        }`}
                      >
                        Blur-Pad Fit
                      </button>
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={() => updateVideo({ reframeCrop: true })}
                        className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                          vid.reframeCrop
                            ? "bg-indigo-600 text-white"
                            : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                        }`}
                      >
                        Center-Crop Fill
                      </button>
                    </div>
                  )}
                </div>

                {/* Flexible On-Screen Visual Video Crop */}
                <div className="rounded-lg border border-zinc-200 bg-zinc-50/70 p-2 space-y-1.5 dark:border-zinc-800 dark:bg-zinc-900/50">
                  <div className="flex items-center justify-between">
                    <span className="text-[10px] font-semibold text-zinc-600 dark:text-zinc-300">
                      Flexible Video Crop (Exact Size)
                    </span>
                    {vid.customCrop && (
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={() => updateVideo({ customCrop: null })}
                        className="text-[10px] font-medium text-rose-500 hover:underline cursor-pointer"
                      >
                        Clear
                      </button>
                    )}
                  </div>
                  {vid.customCrop && (
                    <div className="text-[10px] text-indigo-600 dark:text-indigo-400">
                      Active box: {Math.round(vid.customCrop.x * 100)}%, {Math.round(vid.customCrop.y * 100)}% ·{" "}
                      {Math.round(vid.customCrop.width * 100)}% × {Math.round(vid.customCrop.height * 100)}%
                    </div>
                  )}
                  {onOpenVisualCrop && (
                    <button
                      type="button"
                      disabled={disabled || videoCount === 0}
                      onClick={() => onOpenVisualCrop("video")}
                      className="flex w-full items-center justify-center gap-1.5 rounded-lg border border-indigo-200 bg-indigo-50/80 py-1.5 text-[11px] font-semibold text-indigo-700 transition hover:bg-indigo-100 disabled:opacity-45 dark:border-indigo-900/60 dark:bg-indigo-950/40 dark:text-indigo-300 dark:hover:bg-indigo-950/70 cursor-pointer"
                    >
                      <Crop className="h-3.5 w-3.5" />
                      {vid.customCrop ? "Edit Video Crop on Screen" : "Open Visual Video Crop"}
                    </button>
                  )}
                </div>

                <div className="grid grid-cols-2 gap-1.5">
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ rotate: (vid.rotate + 90) % 360 })
                    }
                    className={`flex items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.rotate > 0
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    <RotateCw className="h-3 w-3" />
                    Rotate {vid.rotate}°
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ flipHorizontal: !vid.flipHorizontal })
                    }
                    className={`flex items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.flipHorizontal
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    <FlipHorizontal2 className="h-3 w-3" />
                    Flip H
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ flipVertical: !vid.flipVertical })
                    }
                    className={`flex items-center justify-center gap-1 rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.flipVertical
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    <FlipVertical2 className="h-3 w-3" />
                    Flip V
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ deinterlace: !vid.deinterlace })
                    }
                    className={`rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.deinterlace
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    Deinterlace
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ videoSharpen: !vid.videoSharpen })
                    }
                    className={`rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.videoSharpen
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    Sharpen
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => updateVideo({ stabilize: !vid.stabilize })}
                    className={`rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.stabilize
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    Stabilize
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ autoCropBlack: !vid.autoCropBlack })
                    }
                    className={`rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.autoCropBlack
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    Auto-Crop Bars
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({
                        videoFade: !vid.videoFade,
                        fadeInSecs: !vid.videoFade ? (vid.fadeInSecs ?? 1) : vid.fadeInSecs,
                        fadeOutSecs: !vid.videoFade ? (vid.fadeOutSecs ?? 1) : vid.fadeOutSecs,
                      })
                    }
                    className={`rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.videoFade
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    Video Fade
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() =>
                      updateVideo({ videoVignette: !vid.videoVignette })
                    }
                    className={`rounded-lg border py-1.5 text-[11px] font-semibold cursor-pointer ${
                      vid.videoVignette
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    Vignette
                  </button>
                </div>

                {/* Video Color Look & .cube 3D LUT */}
                <div className="space-y-1.5 pt-1">
                  <div className="text-[10px] font-semibold text-zinc-500">
                    Video Color Look
                  </div>
                  <div className="grid grid-cols-4 gap-1">
                    {(
                      [
                        { id: "none", label: "Off" },
                        { id: "cinematic", label: "Cinematic" },
                        { id: "vintage", label: "Vintage" },
                        { id: "vivid", label: "Vivid" },
                        { id: "warm", label: "Warm" },
                        { id: "cool", label: "Cool" },
                        { id: "bw_tonal", label: "B&W" },
                        { id: "super8", label: "Super 8" },
                      ] as { id: VideoColorFilter; label: string }[]
                    ).map((cf) => (
                      <button
                        key={cf.id}
                        type="button"
                        disabled={disabled}
                        onClick={() => updateVideo({ colorFilter: cf.id })}
                        className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                          (vid.colorFilter ?? "none") === cf.id
                            ? "bg-indigo-600 text-white"
                            : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                        }`}
                      >
                        {cf.label}
                      </button>
                    ))}
                  </div>
                  <div className="flex items-center justify-between gap-2 rounded-lg border border-zinc-200/80 bg-zinc-50 px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900/60">
                    <span className="text-[10px] font-medium text-zinc-600 dark:text-zinc-400">
                      Video 3D LUT
                    </span>
                    <div className="flex items-center gap-1 min-w-0">
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={onPickVideoLut}
                        title={vid.lutPath ?? "Import .cube 3D LUT for video grading"}
                        className="max-w-[140px] truncate rounded border border-zinc-200 bg-white px-2 py-0.5 text-[10px] font-medium text-zinc-700 hover:border-indigo-400 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200 cursor-pointer"
                      >
                        {vid.lutPath
                          ? vid.lutPath.split(/[\\/]/).pop()
                          : "Import .cube LUT..."}
                      </button>
                      {vid.lutPath && (
                        <button
                          type="button"
                          disabled={disabled}
                          onClick={() => updateVideo({ lutPath: null })}
                          title="Clear video .cube LUT"
                          className="rounded p-0.5 text-zinc-400 hover:bg-zinc-200 hover:text-zinc-700 dark:hover:bg-zinc-700 dark:hover:text-zinc-200 cursor-pointer"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                  </div>
                  {/* Video Tone Sliders & Bottom Caption Bar */}
                  <div className="space-y-1.5 pt-1">
                    {[
                      {
                        label: "Bright",
                        min: -50,
                        max: 50,
                        step: 1,
                        val: Math.round((vid.brightness ?? 0) * 100),
                        set: (v: number) => updateVideo({ brightness: v / 100 }),
                        disp: `${Math.round((vid.brightness ?? 0) * 100)}`,
                      },
                      {
                        label: "Contrast",
                        min: 50,
                        max: 180,
                        step: 2,
                        val: Math.round((vid.contrast ?? 1) * 100),
                        set: (v: number) => updateVideo({ contrast: v / 100 }),
                        disp: `${Math.round((vid.contrast ?? 1) * 100)}%`,
                      },
                      {
                        label: "Saturate",
                        min: 0,
                        max: 200,
                        step: 2,
                        val: Math.round((vid.saturation ?? 1) * 100),
                        set: (v: number) => updateVideo({ saturation: v / 100 }),
                        disp: `${Math.round((vid.saturation ?? 1) * 100)}%`,
                      },
                      {
                        label: "B-Roll Blur",
                        min: 0,
                        max: 20,
                        step: 0.5,
                        val: vid.videoBlur ?? 0,
                        set: (v: number) => updateVideo({ videoBlur: v }),
                        disp: `${vid.videoBlur ?? 0}`,
                      },
                      {
                        label: "Film Grain",
                        min: 0,
                        max: 100,
                        step: 2,
                        val: Math.round((vid.videoGrain ?? 0) * 100),
                        set: (v: number) => updateVideo({ videoGrain: v / 100 }),
                        disp: `${Math.round((vid.videoGrain ?? 0) * 100)}%`,
                      },
                      {
                        label: "Gamma",
                        min: 40,
                        max: 220,
                        step: 5,
                        val: Math.round((vid.videoGamma ?? 1) * 100),
                        set: (v: number) => updateVideo({ videoGamma: v / 100 }),
                        disp: `${(vid.videoGamma ?? 1).toFixed(2)}`,
                      },
                      {
                        label: "Temp",
                        min: -100,
                        max: 100,
                        step: 5,
                        val: Math.round((vid.videoTemperature ?? 0) * 100),
                        set: (v: number) => updateVideo({ videoTemperature: v / 100 }),
                        disp: `${Math.round((vid.videoTemperature ?? 0) * 100)}`,
                      },
                      {
                        label: "Pixelate",
                        min: 0,
                        max: 48,
                        step: 4,
                        val: vid.videoPixelate ?? 0,
                        set: (v: number) => updateVideo({ videoPixelate: v }),
                        disp: (vid.videoPixelate ?? 0) >= 4 ? `${vid.videoPixelate}px` : "Off",
                      },
                    ].map((s) => (
                      <div key={s.label} className="flex items-center gap-2 text-[10px] text-zinc-500">
                        <span className="w-14">{s.label}</span>
                        <input
                          type="range"
                          min={s.min}
                          max={s.max}
                          step={s.step}
                          disabled={disabled}
                          value={s.val}
                          onChange={(e) => s.set(Number(e.target.value))}
                          className="flex-1 accent-indigo-600"
                        />
                        <span className="w-8 text-right">{s.disp}</span>
                      </div>
                    ))}
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>Monochrome Grayscale</span>
                      <input
                        type="checkbox"
                        checked={vid.videoGrayscale ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoGrayscale: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>Low-Light Denoise (hqdn3d)</span>
                      <input
                        type="checkbox"
                        checked={vid.videoDenoise ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoDenoise: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>2.39:1 Cinema Bars</span>
                      <input
                        type="checkbox"
                        checked={vid.cinemaBars ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ cinemaBars: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>LED / Timelapse Deflicker</span>
                      <input
                        type="checkbox"
                        checked={vid.videoDeflicker ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoDeflicker: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>Negative Invert</span>
                      <input
                        type="checkbox"
                        checked={vid.videoNegate ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoNegate: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>Edge-Detect Outline</span>
                      <input
                        type="checkbox"
                        checked={vid.videoEdgeDetect ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoEdgeDetect: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>Motion Blur Trail</span>
                      <input
                        type="checkbox"
                        checked={vid.videoMotionBlur ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoMotionBlur: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <label className="flex items-center justify-between text-[11px] text-zinc-700 dark:text-zinc-300 cursor-pointer">
                      <span>High-Contrast Film Noir</span>
                      <input
                        type="checkbox"
                        checked={vid.videoNoir ?? false}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoNoir: e.target.checked })
                        }
                        className="h-3.5 w-3.5 accent-indigo-600"
                      />
                    </label>
                    <div className="flex items-center justify-between gap-2 text-[11px] text-zinc-700 dark:text-zinc-300">
                      <label className="flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={Boolean(vid.progressBarHex)}
                          disabled={disabled}
                          onChange={(e) =>
                            updateVideo({
                              progressBarHex: e.target.checked ? "#6366f1" : null,
                            })
                          }
                          className="h-3.5 w-3.5 accent-indigo-600"
                        />
                        <span>Animated Progress Bar</span>
                      </label>
                      {vid.progressBarHex && (
                        <input
                          type="color"
                          value={vid.progressBarHex}
                          disabled={disabled}
                          onChange={(e) =>
                            updateVideo({ progressBarHex: e.target.value })
                          }
                          className="h-5 w-7 cursor-pointer rounded border border-zinc-300 bg-transparent p-0 dark:border-zinc-700"
                        />
                      )}
                    </div>
                    <div className="flex items-center justify-between gap-2 text-[11px] text-zinc-700 dark:text-zinc-300">
                      <label className="flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={Boolean(vid.audioWaveHex)}
                          disabled={disabled}
                          onChange={(e) =>
                            updateVideo({
                              audioWaveHex: e.target.checked ? "#6366f1" : null,
                            })
                          }
                          className="h-3.5 w-3.5 accent-indigo-600"
                        />
                        <span>Live Audio Waveform</span>
                      </label>
                      {vid.audioWaveHex && (
                        <input
                          type="color"
                          value={vid.audioWaveHex}
                          disabled={disabled}
                          onChange={(e) =>
                            updateVideo({ audioWaveHex: e.target.value })
                          }
                          className="h-5 w-7 cursor-pointer rounded border border-zinc-300 bg-transparent p-0 dark:border-zinc-700"
                        />
                      )}
                    </div>
                    <div className="space-y-1 text-[11px] text-zinc-700 dark:text-zinc-300">
                      <span className="text-[10px] font-medium text-zinc-500">Lower-Third Title Card</span>
                      <div className="flex items-center gap-1.5">
                        <input
                          type="text"
                          placeholder="Speaker / Topic title..."
                          disabled={disabled}
                          value={vid.lowerThird?.title ?? ""}
                          onChange={(e) => {
                            const title = e.target.value;
                            updateVideo({
                              lowerThird: title.trim()
                                ? {
                                    title,
                                    subtitle: vid.lowerThird?.subtitle ?? "",
                                    accentHex: vid.lowerThird?.accentHex ?? "#6366f1",
                                    startSecs: vid.lowerThird?.startSecs ?? 0.5,
                                    durationSecs: vid.lowerThird?.durationSecs ?? 5.0,
                                  }
                                : null,
                            });
                          }}
                          className="flex-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                        />
                        {vid.lowerThird?.title.trim() && (
                          <input
                            type="color"
                            value={vid.lowerThird.accentHex}
                            disabled={disabled}
                            onChange={(e) =>
                              updateVideo({
                                lowerThird: vid.lowerThird
                                  ? { ...vid.lowerThird, accentHex: e.target.value }
                                  : null,
                              })
                            }
                            className="h-5 w-7 cursor-pointer rounded border border-zinc-300 bg-transparent p-0 dark:border-zinc-700"
                          />
                        )}
                      </div>
                      {vid.lowerThird?.title.trim() && (
                        <input
                          type="text"
                          placeholder="Optional subtitle (e.g. Role / Company)"
                          disabled={disabled}
                          value={vid.lowerThird.subtitle ?? ""}
                          onChange={(e) =>
                            updateVideo({
                              lowerThird: vid.lowerThird
                                ? { ...vid.lowerThird, subtitle: e.target.value }
                                : null,
                            })
                          }
                          className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                        />
                      )}
                    </div>
                    <div className="space-y-1 text-[11px] text-zinc-700 dark:text-zinc-300">
                      <span className="text-[10px] font-medium text-zinc-500">Corner QR Overlay</span>
                      <div className="flex items-center gap-1.5">
                        <input
                          type="text"
                          placeholder="https://... (stamps scannable QR)"
                          disabled={disabled}
                          value={vid.qrOverlay?.content ?? ""}
                          onChange={(e) => {
                            const val = e.target.value;
                            updateVideo({
                              qrOverlay: val.trim()
                                ? {
                                    content: val,
                                    position: vid.qrOverlay?.position ?? "bottom_right",
                                    scalePercent: vid.qrOverlay?.scalePercent ?? 16,
                                    marginPx: vid.qrOverlay?.marginPx ?? 24,
                                    darkHex: vid.qrOverlay?.darkHex ?? "#111827",
                                    lightHex: vid.qrOverlay?.lightHex ?? "#ffffff",
                                    frameLabel: vid.qrOverlay?.frameLabel ?? null,
                                  }
                                : null,
                            });
                          }}
                          className="flex-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                        />
                        {vid.qrOverlay?.content.trim() && (
                          <select
                            value={vid.qrOverlay.position}
                            disabled={disabled}
                            onChange={(e) =>
                              updateVideo({
                                qrOverlay: vid.qrOverlay
                                  ? { ...vid.qrOverlay, position: e.target.value as WatermarkPosition }
                                  : null,
                              })
                            }
                            className="rounded-lg border border-zinc-200 bg-white px-1.5 py-1 text-[10px] dark:border-zinc-800 dark:bg-zinc-900"
                          >
                            <option value="bottom_right">BR</option>
                            <option value="bottom_left">BL</option>
                            <option value="top_right">TR</option>
                            <option value="top_left">TL</option>
                          </select>
                        )}
                      </div>
                    </div>
                    <label className="block space-y-0.5 text-[11px] text-zinc-700 dark:text-zinc-300">
                      <span className="flex justify-between">
                        <span>RGB Glitch Shift</span>
                        <span className="text-zinc-400">
                          {(vid.videoRgbShift ?? 0) === 0 ? "Off" : `${vid.videoRgbShift}px`}
                        </span>
                      </span>
                      <input
                        type="range"
                        min={0}
                        max={16}
                        step={1}
                        value={vid.videoRgbShift ?? 0}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoRgbShift: Number(e.target.value) })
                        }
                        className="w-full accent-indigo-600"
                      />
                    </label>
                    <label className="block space-y-0.5 text-[11px] text-zinc-700 dark:text-zinc-300">
                      <span className="flex justify-between">
                        <span>Video Hue Shift</span>
                        <span className="text-zinc-400">
                          {Math.round(vid.videoHueDeg ?? 0)}°
                        </span>
                      </span>
                      <input
                        type="range"
                        min={-180}
                        max={180}
                        step={5}
                        value={Math.round(vid.videoHueDeg ?? 0)}
                        disabled={disabled}
                        onChange={(e) =>
                          updateVideo({ videoHueDeg: Number(e.target.value) })
                        }
                        className="w-full accent-indigo-600"
                      />
                    </label>
                    <input
                      type="text"
                      disabled={disabled}
                      placeholder="Bottom video caption bar (e.g. Demo v4.8)..."
                      value={vid.captionText ?? ""}
                      onChange={(e) =>
                        updateVideo({ captionText: e.target.value || null })
                      }
                      className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-[11px] dark:border-zinc-800 dark:bg-zinc-900"
                    />
                  </div>
                </div>
              </SectionAccordion>
            )}

          {/* Video/Audio Accordion 3: Audio & Subtitles */}
          <SectionAccordion
            title="Audio, Subtitles & Overlays"
            icon={<Volume2 className="h-3.5 w-3.5" />}
            open={openSections.vid_audio}
            onToggle={() => toggleSection("vid_audio")}
            activeCount={vidAudioCount}
          >
            {vid.target.kind === "audio" && (
              <div className="space-y-2">
                {vid.target.format !== "wav" && vid.target.format !== "flac" && (
                  <div className="grid grid-cols-4 gap-1">
                    {[128, 192, 256, 320].map((br) => (
                      <button
                        key={br}
                        type="button"
                        disabled={disabled}
                        onClick={() => updateVideo({ audioBitrateKbps: br })}
                        className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                          vid.audioBitrateKbps === br
                            ? "bg-indigo-600 text-white"
                            : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                        }`}
                      >
                        {br}k
                      </button>
                    ))}
                  </div>
                )}
                <div className="grid grid-cols-2 gap-2">
                  <select
                    disabled={disabled}
                    value={vid.sampleRateHz ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        sampleRateHz: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  >
                    <option value="">Original Hz</option>
                    <option value={44100}>44.1 kHz</option>
                    <option value={48000}>48 kHz</option>
                  </select>
                  <label className="flex items-center justify-between rounded-lg border border-zinc-200 bg-white px-2.5 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900 cursor-pointer">
                    <span>Mono</span>
                    <input
                      type="checkbox"
                      checked={vid.mono}
                      disabled={disabled}
                      onChange={(e) => updateVideo({ mono: e.target.checked })}
                      className="h-3.5 w-3.5 accent-indigo-600"
                    />
                  </label>
                </div>
                <div className="grid grid-cols-5 gap-1">
                  {[0.75, 1, 1.25, 1.5, 2].map((sp) => (
                    <button
                      key={sp}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateVideo({ speed: sp })}
                      className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                        vid.speed === sp
                          ? "bg-indigo-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                      }`}
                    >
                      {sp}×
                    </button>
                  ))}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    placeholder="Fade In (s)"
                    disabled={disabled}
                    value={vid.fadeInSecs ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        fadeInSecs: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    placeholder="Fade Out (s)"
                    disabled={disabled}
                    value={vid.fadeOutSecs ?? ""}
                    onChange={(e) =>
                      updateVideo({
                        fadeOutSecs: e.target.value
                          ? Number(e.target.value)
                          : null,
                      })
                    }
                    className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                </div>
              </div>
            )}

            <div className="flex items-center gap-2 text-[10px] text-zinc-500">
              <span className="w-16">Gain (dB)</span>
              <input
                type="range"
                min={-12}
                max={12}
                step={1}
                disabled={disabled}
                value={vid.audioGainDb}
                onChange={(e) =>
                  updateVideo({ audioGainDb: Number(e.target.value) })
                }
                className="flex-1 accent-indigo-600"
              />
              <span className="w-10 text-right">
                {vid.audioGainDb > 0 ? `+${vid.audioGainDb}` : vid.audioGainDb}
                dB
              </span>
            </div>

            <div className="space-y-1.5 text-xs">
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Voice Denoise (FFT)</span>
                <input
                  type="checkbox"
                  checked={vid.denoiseAudio}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ denoiseAudio: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Voice Noise Gate</span>
                <input
                  type="checkbox"
                  checked={vid.audioGate ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioGate: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Stereo Chorus / Lo-Fi</span>
                <input
                  type="checkbox"
                  checked={vid.audioChorus ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioChorus: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Underwater / Muffled Audio</span>
                <input
                  type="checkbox"
                  checked={vid.audioMuffle ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioMuffle: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Voice Compressor (Broadcast)</span>
                <input
                  type="checkbox"
                  checked={vid.audioCompress ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioCompress: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Rumble Filter (80 Hz HPF)</span>
                <input
                  type="checkbox"
                  checked={vid.audioHighpass ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioHighpass: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Stereo Widener</span>
                <input
                  type="checkbox"
                  checked={vid.audioStereoWiden ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioStereoWiden: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Peak Limiter (Anti-Clip)</span>
                <input
                  type="checkbox"
                  checked={vid.audioLimiter ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioLimiter: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Studio Reverb (Room)</span>
                <input
                  type="checkbox"
                  checked={vid.audioReverb ?? false}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ audioReverb: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <span>Normalize Loudness (EBU R128)</span>
                <input
                  type="checkbox"
                  checked={vid.normalizeLoudness}
                  disabled={disabled}
                  onChange={(e) =>
                    updateVideo({ normalizeLoudness: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
              </label>
              <div className="flex items-center gap-2 text-[10px] text-zinc-500">
                <span className="w-16">Pitch (st)</span>
                <input
                  type="range"
                  min={-12}
                  max={12}
                  step={0.5}
                  disabled={disabled}
                  value={vid.audioPitchSemitones ?? 0}
                  onChange={(e) =>
                    updateVideo({ audioPitchSemitones: Number(e.target.value) })
                  }
                  className="flex-1 accent-indigo-600"
                />
                <span className="w-8 text-right">
                  {(vid.audioPitchSemitones ?? 0) > 0 ? "+" : ""}
                  {vid.audioPitchSemitones ?? 0}
                </span>
              </div>
              <div className="space-y-1">
                <div className="text-[10px] font-semibold text-zinc-500">
                  Audio EQ Preset
                </div>
                <div className="grid grid-cols-5 gap-1">
                  {(
                    [
                      { id: "none", label: "Flat" },
                      { id: "podcast", label: "Podcast" },
                      { id: "bass_boost", label: "Bass+" },
                      { id: "treble_boost", label: "Treble+" },
                      { id: "telephone", label: "Phone" },
                    ] as { id: AudioEqPreset; label: string }[]
                  ).map((eq) => (
                    <button
                      key={eq.id}
                      type="button"
                      disabled={disabled}
                      onClick={() => updateVideo({ audioEq: eq.id })}
                      className={`rounded-md py-1 text-[10px] font-semibold cursor-pointer ${
                        (vid.audioEq ?? "none") === eq.id
                          ? "bg-indigo-600 text-white"
                          : "border border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
                      }`}
                    >
                      {eq.label}
                    </button>
                  ))}
                </div>
              </div>
              {vid.target.kind === "audio" && (
                <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                  <span>Trim Silence</span>
                  <input
                    type="checkbox"
                    checked={vid.trimSilence}
                    disabled={disabled}
                    onChange={(e) =>
                      updateVideo({ trimSilence: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-indigo-600"
                  />
                </label>
              )}
              {vid.target.kind === "video" && (
                <>
                  <label className="flex items-center justify-between text-zinc-700 dark:text-zinc-300 cursor-pointer">
                    <span className="flex items-center gap-1.5">
                      <VolumeX className="h-3.5 w-3.5 text-zinc-400" />
                      Mute / Remove Audio
                    </span>
                    <input
                      type="checkbox"
                      checked={vid.muteAudio}
                      disabled={disabled}
                      onChange={(e) =>
                        updateVideo({ muteAudio: e.target.checked })
                      }
                      className="h-3.5 w-3.5 accent-indigo-600"
                    />
                  </label>
                  <div className="space-y-1.5 pt-1">
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={onPickSubtitle}
                        className="flex min-w-0 flex-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-left text-[11px] dark:border-zinc-800 dark:bg-zinc-900 cursor-pointer"
                      >
                        <span className="truncate">
                          {vid.subtitlePath
                            ? `Sub: ${vid.subtitlePath.split(/[\\/]/).pop()}`
                            : "Burn-in subtitles (.srt / .vtt)..."}
                        </span>
                      </button>
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={onEditSubtitles}
                        title={vid.subtitlePath ? "Edit cues in Subtitle Quick-Editor" : "Create a new .srt / .vtt file"}
                        className="rounded-lg border border-indigo-200 bg-indigo-50 px-2 py-1 text-[10px] font-medium text-indigo-700 hover:bg-indigo-100 dark:border-indigo-900 dark:bg-indigo-950/60 dark:text-indigo-300 cursor-pointer"
                      >
                        {vid.subtitlePath ? "Edit" : "New"}
                      </button>
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={onAutoTranscript}
                        title="Create subtitles automatically from the speech in a video or audio file"
                        className="rounded-lg border border-indigo-200 bg-indigo-50 px-2 py-1 text-[10px] font-medium text-indigo-700 hover:bg-indigo-100 dark:border-indigo-900 dark:bg-indigo-950/60 dark:text-indigo-300 cursor-pointer"
                      >
                        Auto
                      </button>
                      {vid.subtitlePath && (
                        <button
                          type="button"
                          onClick={() => updateVideo({ subtitlePath: null })}
                          className="p-1 text-zinc-400 hover:text-red-500 cursor-pointer"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                    {vid.subtitlePath && (
                      <div className="space-y-2 rounded-lg border border-indigo-200/70 bg-indigo-50/40 p-2 text-[10px] dark:border-indigo-900/50 dark:bg-indigo-950/20">
                        <div className="flex items-center justify-between font-medium text-indigo-700 dark:text-indigo-300">
                          <span>Subtitle Studio (Reels / TikTok Ready)</span>
                        </div>
                        <div className="space-y-1">
                          <span className="text-zinc-500 dark:text-zinc-400">Placement</span>
                          <div className="grid grid-cols-4 gap-1">
                            {(
                              [
                                ["social_safe", "Reels/TT"],
                                ["bottom", "Bottom"],
                                ["center", "Center"],
                                ["top", "Top"],
                              ] as const
                            ).map(([pos, label]) => {
                              const active = (vid.subtitlePosition ?? "social_safe") === pos;
                              return (
                                <button
                                  key={pos}
                                  type="button"
                                  disabled={disabled}
                                  onClick={() => updateVideo({ subtitlePosition: pos })}
                                  className={`rounded-md border px-1 py-0.5 text-[10px] font-medium transition cursor-pointer ${
                                    active
                                      ? "border-indigo-500 bg-indigo-600 text-white"
                                      : "border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                                  }`}
                                >
                                  {label}
                                </button>
                              );
                            })}
                          </div>
                        </div>
                        <div className="space-y-1">
                          <span className="text-zinc-500 dark:text-zinc-400">Creator Style</span>
                          <div className="grid grid-cols-2 gap-1">
                            {(
                              [
                                ["viral_pill", "Viral Pill"],
                                ["bold_yellow", "Bold Yellow"],
                                ["clean_outline", "Clean Outline"],
                                ["minimal", "Minimal"],
                              ] as const
                            ).map(([st, label]) => {
                              const active = (vid.subtitleStyle ?? "viral_pill") === st;
                              return (
                                <button
                                  key={st}
                                  type="button"
                                  disabled={disabled}
                                  onClick={() => updateVideo({ subtitleStyle: st })}
                                  className={`rounded-md border px-1.5 py-0.5 text-[10px] font-medium transition cursor-pointer ${
                                    active
                                      ? "border-indigo-500 bg-indigo-600 text-white"
                                      : "border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                                  }`}
                                >
                                  {label}
                                </button>
                              );
                            })}
                          </div>
                        </div>
                        <div className="grid grid-cols-2 gap-2">
                          <label className="space-y-0.5">
                            <span className="flex justify-between text-zinc-500 dark:text-zinc-400">
                              <span>Size</span>
                              <span>{(vid.subtitleSizePercent ?? 4.2).toFixed(1)}%</span>
                            </span>
                            <input
                              type="range"
                              min={2.5}
                              max={8.0}
                              step={0.2}
                              value={vid.subtitleSizePercent ?? 4.2}
                              disabled={disabled}
                              onChange={(e) =>
                                updateVideo({ subtitleSizePercent: Number(e.target.value) })
                              }
                              className="w-full accent-indigo-600"
                            />
                          </label>
                          <label className="space-y-0.5">
                            <span className="text-zinc-500 dark:text-zinc-400">Sync Offset (s)</span>
                            <input
                              type="number"
                              min={-60}
                              max={60}
                              step={0.1}
                              value={vid.subtitleOffsetSecs ?? 0}
                              disabled={disabled}
                              onChange={(e) =>
                                updateVideo({
                                  subtitleOffsetSecs: Number(e.target.value) || 0,
                                })
                              }
                              className="w-full rounded border border-zinc-200 bg-white px-1.5 py-0.5 text-[10px] dark:border-zinc-700 dark:bg-zinc-900"
                            />
                          </label>
                        </div>
                        <div className="flex items-center justify-between gap-2 pt-0.5 text-zinc-600 dark:text-zinc-300">
                          <label className="flex items-center gap-1.5 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={Boolean(vid.subtitleKaraoke)}
                              disabled={disabled}
                              onChange={(e) =>
                                updateVideo({ subtitleKaraoke: e.target.checked })
                              }
                              className="h-3.5 w-3.5 accent-indigo-600"
                            />
                            <span>Karaoke Word Highlight</span>
                          </label>
                          {vid.subtitleKaraoke && (
                            <input
                              type="color"
                              value={vid.subtitleAccentHex ?? "#facc15"}
                              disabled={disabled}
                              onChange={(e) =>
                                updateVideo({ subtitleAccentHex: e.target.value })
                              }
                              title="Active word highlight color"
                              className="h-4 w-6 cursor-pointer rounded border border-zinc-300 bg-transparent p-0 dark:border-zinc-700"
                            />
                          )}
                        </div>
                        <label className="flex items-center justify-between text-zinc-600 dark:text-zinc-300 cursor-pointer pt-0.5">
                          <span>Also soft-mux track (YouTube / VLC)</span>
                          <input
                            type="checkbox"
                            checked={Boolean(vid.subtitleSoftMux)}
                            disabled={disabled}
                            onChange={(e) =>
                              updateVideo({ subtitleSoftMux: e.target.checked })
                            }
                            className="h-3.5 w-3.5 accent-indigo-600"
                          />
                        </label>
                      </div>
                    )}
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={onPickReplaceAudio}
                        className="flex min-w-0 flex-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-left text-[11px] dark:border-zinc-800 dark:bg-zinc-900 cursor-pointer"
                      >
                        <span className="truncate">
                          {vid.replaceAudioPath
                            ? `Audio: ${vid.replaceAudioPath.split(/[\\/]/).pop()}`
                            : "Replace / add audio track..."}
                        </span>
                      </button>
                      {vid.replaceAudioPath && (
                        <button
                          type="button"
                          onClick={() =>
                            updateVideo({ replaceAudioPath: null, mixAudioVolume: null })
                          }
                          className="p-1 text-zinc-400 hover:text-red-500 cursor-pointer"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                    {vid.replaceAudioPath && (
                      <div className="space-y-1.5 rounded-lg border border-zinc-200 bg-zinc-50/70 p-2 text-[10px] dark:border-zinc-800 dark:bg-zinc-900/60">
                        <div className="grid grid-cols-2 gap-1">
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() => updateVideo({ mixAudioVolume: null })}
                            className={`rounded-md border px-1.5 py-0.5 font-medium transition cursor-pointer ${
                              vid.mixAudioVolume == null
                                ? "border-indigo-500 bg-indigo-600 text-white"
                                : "border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                            }`}
                          >
                            Replace Audio
                          </button>
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() =>
                              updateVideo({ mixAudioVolume: vid.mixAudioVolume ?? 0.25 })
                            }
                            className={`rounded-md border px-1.5 py-0.5 font-medium transition cursor-pointer ${
                              vid.mixAudioVolume != null
                                ? "border-indigo-500 bg-indigo-600 text-white"
                                : "border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                            }`}
                          >
                            Mix Background
                          </button>
                        </div>
                        {vid.mixAudioVolume != null && (
                          <label className="block space-y-0.5">
                            <span className="flex justify-between text-zinc-500 dark:text-zinc-400">
                              <span>Music Volume</span>
                              <span>{Math.round(vid.mixAudioVolume * 100)}%</span>
                            </span>
                            <input
                              type="range"
                              min={5}
                              max={100}
                              step={5}
                              value={Math.round(vid.mixAudioVolume * 100)}
                              disabled={disabled}
                              onChange={(e) =>
                                updateVideo({ mixAudioVolume: Number(e.target.value) / 100 })
                              }
                              className="w-full accent-indigo-600"
                            />
                          </label>
                        )}
                      </div>
                    )}
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        disabled={disabled}
                        onClick={onPickVideoWatermark}
                        className="flex min-w-0 flex-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-left text-[11px] dark:border-zinc-800 dark:bg-zinc-900 cursor-pointer"
                      >
                        <span className="truncate">
                          {vid.watermark
                            ? `Logo: ${vid.watermark.imagePath.split(/[\\/]/).pop()}`
                            : "Add video logo watermark..."}
                        </span>
                      </button>
                      {vid.watermark && (
                        <button
                          type="button"
                          onClick={() => updateVideo({ watermark: null })}
                          className="p-1 text-zinc-400 hover:text-red-500 cursor-pointer"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                    {vid.watermark && (
                      <WatermarkControls
                        position={vid.watermark.position}
                        sizePercent={vid.watermark.scalePercent}
                        sizeLabel="Size"
                        sizeMin={3}
                        sizeMax={80}
                        opacity={vid.watermark.opacity}
                        marginPx={vid.watermark.marginPx}
                        customX={vid.watermark.customX}
                        customY={vid.watermark.customY}
                        disabled={disabled}
                        onChange={(patch) =>
                          updateVideo({
                            watermark: {
                              ...vid.watermark!,
                              ...(patch.position !== undefined ? { position: patch.position } : {}),
                              ...(patch.sizePercent !== undefined ? { scalePercent: patch.sizePercent } : {}),
                              ...(patch.opacity !== undefined ? { opacity: patch.opacity } : {}),
                              ...(patch.marginPx !== undefined ? { marginPx: patch.marginPx } : {}),
                              ...(patch.customX !== undefined ? { customX: patch.customX } : {}),
                              ...(patch.customY !== undefined ? { customY: patch.customY } : {}),
                            },
                          })
                        }
                      />
                    )}

                    {/* Video Text / Diagonal Tiled Watermark */}
                    <div className="pt-1 space-y-1.5">
                      <input
                        type="text"
                        disabled={disabled}
                        placeholder="Add video text watermark (e.g. © 2026 Wandel)..."
                        value={vid.textWatermark?.text ?? ""}
                        onChange={(e) => {
                          const txt = e.target.value;
                          if (!txt) {
                            updateVideo({ textWatermark: null });
                          } else {
                            updateVideo({
                              textWatermark: vid.textWatermark
                                ? { ...vid.textWatermark, text: txt }
                                : {
                                    text: txt,
                                    fontSizePercent: 4.5,
                                    color: "#ffffff",
                                    opacity: 0.85,
                                    marginPx: 24,
                                    position: "bottom_right",
                                    tiled: false,
                                  },
                            });
                          }
                        }}
                        className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-[11px] dark:border-zinc-800 dark:bg-zinc-900"
                      />
                      {vid.textWatermark && (
                        <div className="space-y-1.5">
                          <WatermarkControls
                            position={vid.textWatermark.position}
                            sizePercent={vid.textWatermark.fontSizePercent}
                            sizeLabel="Font Size"
                            sizeMin={1.5}
                            sizeMax={18}
                            sizeStep={0.5}
                            opacity={vid.textWatermark.opacity}
                            marginPx={vid.textWatermark.marginPx}
                            customX={vid.textWatermark.customX}
                            customY={vid.textWatermark.customY}
                            color={vid.textWatermark.color}
                            disabled={disabled}
                            onChange={(patch) =>
                              updateVideo({
                                textWatermark: {
                                  ...vid.textWatermark!,
                                  ...(patch.position !== undefined ? { position: patch.position } : {}),
                                  ...(patch.sizePercent !== undefined ? { fontSizePercent: patch.sizePercent } : {}),
                                  ...(patch.opacity !== undefined ? { opacity: patch.opacity } : {}),
                                  ...(patch.marginPx !== undefined ? { marginPx: patch.marginPx } : {}),
                                  ...(patch.customX !== undefined ? { customX: patch.customX } : {}),
                                  ...(patch.customY !== undefined ? { customY: patch.customY } : {}),
                                  ...(patch.color !== undefined ? { color: patch.color } : {}),
                                },
                              })
                            }
                          />
                          <label className="flex items-center gap-2 text-[11px] text-zinc-600 dark:text-zinc-400 cursor-pointer">
                            <input
                              type="checkbox"
                              checked={Boolean(vid.textWatermark.tiled)}
                              disabled={disabled}
                              onChange={(e) =>
                                updateVideo({
                                  textWatermark: {
                                    ...vid.textWatermark!,
                                    tiled: e.target.checked,
                                  },
                                })
                              }
                              className="h-3.5 w-3.5 accent-indigo-600"
                            />
                            Tile watermark diagonally across entire video
                          </label>
                        </div>
                      )}
                    </div>

                    {/* Optional Video Watermark Time Window */}
                    {(vid.watermark || vid.textWatermark) && (
                      <div className="grid grid-cols-2 gap-1.5 pt-1">
                        <input
                          type="number"
                          min={0}
                          step={0.5}
                          disabled={disabled}
                          placeholder="Show From (s)"
                          value={vid.watermarkStartSecs ?? ""}
                          onChange={(e) =>
                            updateVideo({
                              watermarkStartSecs: e.target.value
                                ? Number(e.target.value)
                                : null,
                            })
                          }
                          className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[11px] dark:border-zinc-800 dark:bg-zinc-900"
                        />
                        <input
                          type="number"
                          min={0}
                          step={0.5}
                          disabled={disabled}
                          placeholder="Hide After (s)"
                          value={vid.watermarkEndSecs ?? ""}
                          onChange={(e) =>
                            updateVideo({
                              watermarkEndSecs: e.target.value
                                ? Number(e.target.value)
                                : null,
                            })
                          }
                          className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[11px] dark:border-zinc-800 dark:bg-zinc-900"
                        />
                      </div>
                    )}
                  </div>
                </>
              )}
            </div>
          </SectionAccordion>
        </div>
      )}

      {/* Shared Accordion: Resize */}
      {!(activeTab === "video" && vid.target.kind === "audio") && (
        <SectionAccordion
          title="Resize"
          icon={<Maximize2 className="h-3.5 w-3.5" />}
          open={openSections.resize}
          onToggle={() => toggleSection("resize")}
          activeCount={currentResize.mode !== "original" ? 1 : 0}
        >
          <div className="grid grid-cols-4 gap-1 rounded-xl bg-zinc-200/70 p-1 dark:bg-zinc-900">
            {(
              [
                { id: "original", label: "Original" },
                { id: "max_dimensions", label: "Max" },
                { id: "exact", label: "Exact" },
                { id: "percentage", label: "%" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                disabled={disabled}
                onClick={() => {
                  if (opt.id === "original") setResize({ mode: "original" });
                  else if (opt.id === "max_dimensions")
                    setResize({
                      mode: "max_dimensions",
                      width: 1920,
                      height: null,
                    });
                  else if (opt.id === "exact")
                    setResize({
                      mode: "exact",
                      width: 1280,
                      height: 720,
                      keep_aspect_ratio: true,
                    });
                  else setResize({ mode: "percentage", percent: 50 });
                }}
                className={`rounded-lg py-1 text-[11px] font-semibold cursor-pointer ${
                  currentResize.mode === opt.id
                    ? "bg-white text-zinc-900 shadow-sm dark:bg-zinc-800 dark:text-zinc-100"
                    : "text-zinc-500 dark:text-zinc-400"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>

          {currentResize.mode === "max_dimensions" && (
            <div className="grid grid-cols-2 gap-2">
              <input
                type="number"
                min={16}
                placeholder="Max Width"
                disabled={disabled}
                value={currentResize.width ?? ""}
                onChange={(e) =>
                  setResize({
                    ...currentResize,
                    width: e.target.value ? Number(e.target.value) : null,
                  })
                }
                className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
              />
              <input
                type="number"
                min={16}
                placeholder="Max Height"
                disabled={disabled}
                value={currentResize.height ?? ""}
                onChange={(e) =>
                  setResize({
                    ...currentResize,
                    height: e.target.value ? Number(e.target.value) : null,
                  })
                }
                className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
              />
            </div>
          )}

          {currentResize.mode === "exact" && (
            <div className="space-y-2">
              <div className="grid grid-cols-2 gap-2">
                <input
                  type="number"
                  min={16}
                  disabled={disabled}
                  value={currentResize.width}
                  onChange={(e) =>
                    setResize({
                      ...currentResize,
                      width: Math.max(16, Number(e.target.value) || 16),
                    })
                  }
                  className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                />
                <input
                  type="number"
                  min={16}
                  disabled={disabled}
                  value={currentResize.height}
                  onChange={(e) =>
                    setResize({
                      ...currentResize,
                      height: Math.max(16, Number(e.target.value) || 16),
                    })
                  }
                  className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                />
              </div>
              <label className="flex items-center gap-2 text-xs text-zinc-600 dark:text-zinc-400 cursor-pointer">
                <input
                  type="checkbox"
                  checked={currentResize.keep_aspect_ratio}
                  disabled={disabled}
                  onChange={(e) =>
                    setResize({
                      ...currentResize,
                      keep_aspect_ratio: e.target.checked,
                    })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
                Lock aspect ratio
              </label>
            </div>
          )}

          {currentResize.mode === "percentage" && (
            <div>
              <div className="mb-1 flex justify-between text-xs">
                <span className="text-zinc-500">Scale</span>
                <span className="font-semibold text-indigo-500">
                  {currentResize.percent}%
                </span>
              </div>
              <input
                type="range"
                min={10}
                max={200}
                step={5}
                disabled={disabled}
                value={currentResize.percent}
                onChange={(e) =>
                  setResize({
                    mode: "percentage",
                    percent: Number(e.target.value),
                  })
                }
                className="w-full accent-indigo-600"
              />
            </div>
          )}

          {currentResize.mode !== "original" && (
            <label className="flex items-center gap-2 text-xs text-zinc-600 dark:text-zinc-400 cursor-pointer">
              <input
                type="checkbox"
                checked={currentNeverUpscale}
                disabled={disabled}
                onChange={(e) => setNeverUpscale(e.target.checked)}
                className="h-3.5 w-3.5 accent-indigo-600"
              />
              Don't upscale smaller files
            </label>
          )}
        </SectionAccordion>
      )}

      {/* Shared Accordion: Output, Privacy & Automation */}
      <SectionAccordion
        title="Output & Automation"
        icon={<Folder className="h-3.5 w-3.5" />}
        open={openSections.output}
        onToggle={() => toggleSection("output")}
        activeCount={outputCount}
      >
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            disabled={disabled}
            onClick={onPickOutputDir}
            className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-left text-xs text-zinc-700 transition hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300 cursor-pointer"
          >
            <Folder className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
            <span className="truncate">
              {settings.output.outputDir ?? "Same folder as source"}
            </span>
          </button>
          {settings.output.outputDir && (
            <button
              type="button"
              disabled={disabled}
              onClick={() => updateOutput({ outputDir: null })}
              className="rounded-lg border border-zinc-200 p-1.5 text-zinc-500 hover:bg-zinc-100 dark:border-zinc-800 cursor-pointer"
            >
              <RotateCcw className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        <label className="flex items-center justify-between text-xs text-zinc-700 dark:text-zinc-300 cursor-pointer">
          <span className="flex items-center gap-1.5">
            <ShieldCheck className="h-3.5 w-3.5 text-emerald-500" />
            Strip EXIF &amp; Metadata
          </span>
          <input
            type="checkbox"
            checked={
              activeTab === "image" ? img.stripMetadata : vid.stripMetadata
            }
            disabled={disabled}
            onChange={(e) => {
              if (activeTab === "image")
                updateImage({ stripMetadata: e.target.checked });
              else updateVideo({ stripMetadata: e.target.checked });
            }}
            className="h-3.5 w-3.5 accent-indigo-600"
          />
        </label>

        <label className="flex items-center justify-between text-xs text-zinc-700 dark:text-zinc-300 cursor-pointer">
          <span>Bundle outputs into .zip</span>
          <input
            type="checkbox"
            checked={settings.output.bundleZip}
            disabled={disabled}
            onChange={(e) => updateOutput({ bundleZip: e.target.checked })}
            className="h-3.5 w-3.5 accent-indigo-600"
          />
        </label>

        <label className="flex items-center justify-between text-xs text-zinc-700 dark:text-zinc-300 cursor-pointer">
          <span className="flex items-center gap-1.5">
            <Trash2 className="h-3.5 w-3.5 text-amber-500" />
            Move originals to Trash
          </span>
          <input
            type="checkbox"
            checked={settings.output.trashOriginals}
            disabled={disabled}
            onChange={(e) => updateOutput({ trashOriginals: e.target.checked })}
            className="h-3.5 w-3.5 accent-indigo-600"
          />
        </label>

        <div className="space-y-1.5">
          <input
            type="text"
            placeholder="Rename template: {date}_{name}_{index:03}"
            disabled={disabled}
            value={settings.output.renameTemplate}
            onChange={(e) => updateOutput({ renameTemplate: e.target.value })}
            className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
          />
          <div className="flex flex-wrap gap-1">
            {["{date}", "{name}", "{index:03}", "{width}x{height}", "{format}"].map((tok) => (
              <button
                key={tok}
                type="button"
                disabled={disabled}
                onClick={() =>
                  updateOutput({
                    renameTemplate: settings.output.renameTemplate
                      ? `${settings.output.renameTemplate}_${tok}`
                      : tok,
                  })
                }
                className="rounded-md border border-zinc-200 bg-zinc-50 px-1.5 py-0.5 font-mono text-[10px] text-zinc-600 transition hover:border-indigo-400 hover:text-indigo-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
              >
                +{tok}
              </button>
            ))}
          </div>
          {settings.output.renameTemplate.trim() && (
            <div className="truncate rounded-md bg-indigo-500/10 px-2 py-1 font-mono text-[10px] text-indigo-600 dark:text-indigo-400">
              Preview:{" "}
              {settings.output.renameTemplate
                .replace(/\{date\}/g, new Date().toISOString().slice(0, 10))
                .replace(/\{name\}/g, "photo")
                .replace(/\{index:03\}/g, "001")
                .replace(/\{index:02\}/g, "01")
                .replace(/\{index\}/g, "1")
                .replace(/\{width\}/g, "1920")
                .replace(/\{height\}/g, "1080")
                .replace(/\{format\}/g, activeTab === "image" ? img.format : "mp4")}
              .{activeTab === "image" ? img.format : "mp4"}
            </div>
          )}
        </div>

        <input
          type="text"
          placeholder="Filename suffix (e.g. _min)"
          disabled={disabled}
          value={settings.output.suffix}
          onChange={(e) => updateOutput({ suffix: e.target.value })}
          className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
        />

        {settings.output.outputDir && (
          <label className="flex items-center gap-2 text-xs text-zinc-600 dark:text-zinc-400 cursor-pointer">
            <input
              type="checkbox"
              checked={settings.output.preserveFolderStructure}
              disabled={disabled}
              onChange={(e) =>
                updateOutput({ preserveFolderStructure: e.target.checked })
              }
              className="h-3.5 w-3.5 accent-indigo-600"
            />
            Preserve subfolder structure
          </label>
        )}

        <div>
          <div className="mb-1 flex justify-between text-[11px] text-zinc-500">
            <span>CPU Threads</span>
            <span>
              {settings.maxCpuThreads
                ? `${settings.maxCpuThreads} cores`
                : `All (${hardware?.cpuCores ?? "Auto"})`}
            </span>
          </div>
          <input
            type="range"
            min={1}
            max={hardware?.cpuCores ?? 16}
            disabled={disabled}
            value={settings.maxCpuThreads ?? hardware?.cpuCores ?? 8}
            onChange={(e) => {
              const val = Number(e.target.value);
              onChange({
                ...settings,
                maxCpuThreads:
                  hardware && val >= hardware.cpuCores ? null : val,
              });
            }}
            className="w-full accent-indigo-600"
          />
        </div>

        <label className="flex items-center gap-2 text-xs text-zinc-600 dark:text-zinc-400 cursor-pointer">
          <input
            type="checkbox"
            checked={minimizeToTray}
            onChange={(e) => onToggleMinimizeToTray(e.target.checked)}
            className="h-3.5 w-3.5 accent-indigo-600"
          />
          Keep running in Menu Bar / Tray
        </label>
      </SectionAccordion>

      <SectionAccordion
        title="Branding, Copyright & Custom Tags"
        icon={<Stamp className="h-3.5 w-3.5" />}
        open={openSections.branding}
        onToggle={() => toggleSection("branding")}
      >
        {(() => {
          const branding = settings.branding ?? DEFAULT_BRANDING;
          const updateBranding = (patch: Partial<typeof branding>) =>
            onChange({
              ...settings,
              branding: { ...branding, ...patch },
            });
          return (
            <div className="space-y-2">
              <label className="flex items-center gap-2 text-xs text-zinc-700 dark:text-zinc-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={branding.embedWandelBranding}
                  disabled={disabled}
                  onChange={(e) =>
                    updateBranding({ embedWandelBranding: e.target.checked })
                  }
                  className="h-3.5 w-3.5 accent-indigo-600"
                />
                Embed Wandel name &amp; copyright on exports
              </label>
              {branding.embedWandelBranding && (
                <div className="space-y-1.5 pt-1">
                  <input
                    type="text"
                    value={branding.creatorName}
                    disabled={disabled}
                    onChange={(e) =>
                      updateBranding({ creatorName: e.target.value })
                    }
                    placeholder="Creator / Brand (e.g. Wandel)"
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                  <input
                    type="text"
                    value={branding.copyright}
                    disabled={disabled}
                    onChange={(e) =>
                      updateBranding({ copyright: e.target.value })
                    }
                    placeholder="Copyright (e.g. © Wandel)"
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                  <input
                    type="text"
                    value={branding.credit}
                    disabled={disabled}
                    onChange={(e) =>
                      updateBranding({ credit: e.target.value })
                    }
                    placeholder="Credit line (e.g. Created with Wandel)"
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                  />
                  <div className="pt-1">
                    <CustomTagsEditor
                      compact
                      tags={branding.customTags}
                      onChange={(next) => updateBranding({ customTags: next })}
                      title="Custom Export Tags"
                    />
                  </div>
                </div>
              )}
            </div>
          );
        })()}
      </SectionAccordion>
    </div>
  );
}
