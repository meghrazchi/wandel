import { useEffect, useRef, useState } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { Camera, Check, Crop, Move, Pause, Play, RotateCcw, Scissors, Smartphone, X } from "lucide-react";
import {
  NormalizedCrop,
  QueueItem,
  SubtitleCue,
  SubtitlePosition,
  SubtitleStyle,
  TextWatermarkSettings,
  WatermarkPosition,
  WatermarkSettings,
  formatDuration,
} from "../types";
import {
  CropAspectLock,
  CropGuideMode,
  CropToolbar,
  InteractiveCropOverlay,
} from "./InteractiveCropBox";

interface VideoPreviewModalProps {
  item: QueueItem;
  trimStartSecs: number | null;
  trimEndSecs: number | null;
  initialCropMode?: boolean;
  videoCrop?: NormalizedCrop | null;
  videoWatermark?: WatermarkSettings | null;
  videoTextWatermark?: TextWatermarkSettings | null;
  videoCaption?: string | null;
  subtitlePath?: string | null;
  subtitlePosition?: SubtitlePosition;
  subtitleStyle?: SubtitleStyle;
  subtitleSizePercent?: number;
  subtitleOffsetSecs?: number;
  subtitleKaraoke?: boolean;
  subtitleAccentHex?: string;
  progressBarHex?: string | null;
  watermarkStartSecs?: number | null;
  watermarkEndSecs?: number | null;
  onUpdateWatermarkPos?: (kind: "logo" | "text", x: number, y: number) => void;
  onApplyVideoCrop?: (crop: NormalizedCrop | null) => void;
  onApplyTrim: (start: number | null, end: number | null) => void;
  onClose: () => void;
}

function positionToPercent(
  pos: WatermarkPosition,
  customX?: number | null,
  customY?: number | null
): { left: string; top: string; transform: string } {
  switch (pos) {
    case "top_left":
      return { left: "4%", top: "5%", transform: "translate(0%, 0%)" };
    case "top_center":
      return { left: "50%", top: "5%", transform: "translate(-50%, 0%)" };
    case "top_right":
      return { left: "96%", top: "5%", transform: "translate(-100%, 0%)" };
    case "middle_left":
      return { left: "4%", top: "50%", transform: "translate(0%, -50%)" };
    case "center":
      return { left: "50%", top: "50%", transform: "translate(-50%, -50%)" };
    case "middle_right":
      return { left: "96%", top: "50%", transform: "translate(-100%, -50%)" };
    case "bottom_left":
      return { left: "4%", top: "95%", transform: "translate(0%, -100%)" };
    case "bottom_center":
      return { left: "50%", top: "95%", transform: "translate(-50%, -100%)" };
    case "bottom_right":
      return { left: "96%", top: "95%", transform: "translate(-100%, -100%)" };
    case "custom": {
      const nx = Math.min(1, Math.max(0, customX ?? 0.5)) * 100;
      const ny = Math.min(1, Math.max(0, customY ?? 0.5)) * 100;
      return {
        left: `${nx.toFixed(1)}%`,
        top: `${ny.toFixed(1)}%`,
        transform: `translate(-${nx.toFixed(1)}%, -${ny.toFixed(1)}%)`,
      };
    }
  }
}

export function VideoPreviewModal({
  item,
  trimStartSecs,
  trimEndSecs,
  initialCropMode = false,
  videoCrop,
  videoWatermark,
  videoTextWatermark,
  videoCaption,
  subtitlePath,
  subtitlePosition = "social_safe",
  subtitleStyle = "viral_pill",
  subtitleSizePercent = 4.2,
  subtitleOffsetSecs = 0,
  subtitleKaraoke = false,
  subtitleAccentHex = "#facc15",
  progressBarHex = null,
  watermarkStartSecs,
  watermarkEndSecs,
  onUpdateWatermarkPos,
  onApplyVideoCrop,
  onApplyTrim,
  onClose,
}: VideoPreviewModalProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const draggingWmRef = useRef(false);
  const [duration, setDuration] = useState<number>(item.durationSecs ?? 0);
  const [currentTime, setCurrentTime] = useState<number>(trimStartSecs ?? 0);
  const [cropMode, setCropMode] = useState(initialCropMode);
  const [cropBox, setCropBox] = useState<NormalizedCrop>(
    videoCrop ?? { x: 0.1, y: 0.1, width: 0.8, height: 0.8 }
  );
  const [cropAspectLock, setCropAspectLock] = useState<CropAspectLock>("free");
  const [cropSizeLocked, setCropSizeLocked] = useState(false);
  const [cropGuideMode, setCropGuideMode] = useState<CropGuideMode>("thirds");
  const [videoDims, setVideoDims] = useState<{ w: number; h: number }>({
    w: item.width ?? 1280,
    h: item.height ?? 720,
  });
  const [isPlaying, setIsPlaying] = useState(false);
  const [dragWmMode, setDragWmMode] = useState(false);
  const [showSafeZone, setShowSafeZone] = useState(false);
  const [subCues, setSubCues] = useState<SubtitleCue[]>([]);
  const [start, setStart] = useState<number>(trimStartSecs ?? 0);
  const [end, setEnd] = useState<number>(
    trimEndSecs ?? item.durationSecs ?? 0
  );
  const [snapshotStatus, setSnapshotStatus] = useState<string | null>(null);

  const srcUrl = convertFileSrc(item.path);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    if (!subtitlePath) {
      setSubCues([]);
      return;
    }
    let cancelled = false;
    invoke<SubtitleCue[]>("parse_subtitles_preview", {
      path: subtitlePath,
      offsetSecs: subtitleOffsetSecs,
    })
      .then((cues) => {
        if (!cancelled) setSubCues(cues);
      })
      .catch(() => {
        if (!cancelled) setSubCues([]);
      });
    return () => {
      cancelled = true;
    };
  }, [subtitlePath, subtitleOffsetSecs]);

  const handleLoadedMetadata = () => {
    const v = videoRef.current;
    if (!v || !Number.isFinite(v.duration)) return;
    if (v.videoWidth > 0 && v.videoHeight > 0) {
      setVideoDims({ w: v.videoWidth, h: v.videoHeight });
    }
    setDuration(v.duration);
    if (!trimEndSecs || trimEndSecs > v.duration) {
      setEnd(v.duration);
    }
    if (start > 0 && start < v.duration) {
      v.currentTime = start;
    }
  };

  const handleTimeUpdate = () => {
    const v = videoRef.current;
    if (!v) return;
    setCurrentTime(v.currentTime);
    if (end > 0 && v.currentTime >= end) {
      v.pause();
      v.currentTime = start;
      setIsPlaying(false);
    }
  };

  const togglePlay = () => {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) {
      if (v.currentTime < start || v.currentTime >= end) {
        v.currentTime = start;
      }
      void v.play();
      setIsPlaying(true);
    } else {
      v.pause();
      setIsPlaying(false);
    }
  };

  const handleCaptureFrame = async () => {
    const v = videoRef.current;
    const ts = v ? v.currentTime : currentTime;
    const defaultName = item.fileName.replace(/\.[^.]+$/, `_frame_${Math.round(ts)}s.png`);
    const dest = await save({
      title: "Save Video Frame Snapshot",
      defaultPath: defaultName,
      filters: [{ name: "PNG Image", extensions: ["png"] }],
    });
    if (!dest) return;
    try {
      await invoke("capture_video_frame", {
        path: item.path,
        timestampSecs: ts,
        outputPath: dest,
      });
      setSnapshotStatus("Frame saved!");
      setTimeout(() => setSnapshotStatus(null), 2500);
    } catch (err) {
      setSnapshotStatus(`Error: ${String(err)}`);
    }
  };

  const effectiveEnd = end > 0 ? end : duration;
  const clipLen = Math.max(0, effectiveEnd - start);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-6 backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="flex max-h-[90vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-800 dark:bg-zinc-950"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-3.5 dark:border-zinc-800">
          <div className="min-w-0">
            <h3 className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              Video Preview & Visual Trim: {item.fileName}
            </h3>
            <p className="text-xs text-zinc-500">
              Selected range: {start.toFixed(1)}s → {effectiveEnd.toFixed(1)}s ({clipLen.toFixed(1)}s)
            </p>
          </div>
          <div className="flex items-center gap-2">
            {snapshotStatus && (
              <span className="rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-xs font-medium text-emerald-500">
                {snapshotStatus}
              </span>
            )}
            {onApplyVideoCrop && (
              <button
                type="button"
                onClick={() => {
                  setCropMode((v) => !v);
                  setDragWmMode(false);
                }}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition cursor-pointer ${
                  cropMode || videoCrop
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-200 bg-white text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
                }`}
              >
                <Crop className="h-3.5 w-3.5" />
                {cropMode ? "Cropping" : videoCrop ? "Edit Crop" : "Crop Video"}
              </button>
            )}
            {(videoWatermark || (videoTextWatermark && !videoTextWatermark.tiled)) &&
              onUpdateWatermarkPos && (
                <button
                  type="button"
                  onClick={() => {
                    setDragWmMode((v) => !v);
                    setCropMode(false);
                  }}
                  className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition cursor-pointer ${
                    dragWmMode
                      ? "border-indigo-500 bg-indigo-600 text-white"
                      : "border-zinc-200 bg-white text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
                  }`}
                >
                  <Move className="h-3.5 w-3.5" />
                  {dragWmMode ? "Dragging Watermark" : "Drag Watermark"}
                </button>
              )}
            <button
              type="button"
              onClick={() => setShowSafeZone((v) => !v)}
              title="Overlay Instagram Reels / TikTok UI safe-zone margins"
              className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition cursor-pointer ${
                showSafeZone
                  ? "border-emerald-500 bg-emerald-600 text-white"
                  : "border-zinc-200 bg-white text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
              }`}
            >
              <Smartphone className="h-3.5 w-3.5" />
              Reels Safe
            </button>
            <button
              type="button"
              onClick={handleCaptureFrame}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
            >
              <Camera className="h-3.5 w-3.5 text-indigo-500" />
              Save Frame
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-zinc-100 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-100 cursor-pointer"
            >
              <X className="h-4.5 w-4.5" />
            </button>
          </div>
        </div>

        {/* Video Player with Live Watermark Overlay */}
        <div className="flex flex-1 items-center justify-center bg-black p-4 min-h-[300px]">
          <div
            ref={stageRef}
            className="relative inline-flex max-h-[54vh] max-w-full overflow-hidden rounded-lg select-none"
            onPointerDown={(e) => {
              if (!dragWmMode || !onUpdateWatermarkPos || !stageRef.current) return;
              e.preventDefault();
              draggingWmRef.current = true;
              const rect = stageRef.current.getBoundingClientRect();
              const nx = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
              const ny = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height));
              const targetKind = videoWatermark ? "logo" : "text";
              onUpdateWatermarkPos(targetKind, nx, ny);
            }}
            onPointerMove={(e) => {
              if (!draggingWmRef.current || !onUpdateWatermarkPos || !stageRef.current) return;
              const rect = stageRef.current.getBoundingClientRect();
              const nx = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
              const ny = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height));
              const targetKind = videoWatermark ? "logo" : "text";
              onUpdateWatermarkPos(targetKind, nx, ny);
            }}
            onPointerUp={() => {
              draggingWmRef.current = false;
            }}
            onPointerLeave={() => {
              draggingWmRef.current = false;
            }}
          >
            <video
              ref={videoRef}
              src={srcUrl}
              onLoadedMetadata={handleLoadedMetadata}
              onTimeUpdate={handleTimeUpdate}
              onEnded={() => setIsPlaying(false)}
              onClick={dragWmMode || cropMode ? undefined : togglePlay}
              className={`max-h-[54vh] max-w-full rounded-lg ${
                dragWmMode || cropMode ? "cursor-crosshair" : "cursor-pointer"
              }`}
            />
            {showSafeZone && (
              <div className="pointer-events-none absolute inset-0 z-10">
                <div className="absolute inset-x-0 top-0 h-[12%] border-b border-dashed border-rose-400/70 bg-rose-500/20 flex items-center justify-center">
                  <span className="rounded bg-black/60 px-1.5 py-0.5 text-[9px] font-medium text-rose-200">
                    Top UI / Status Bar
                  </span>
                </div>
                <div className="absolute right-0 top-[12%] bottom-[22%] w-[15%] border-l border-dashed border-rose-400/70 bg-rose-500/20 flex items-center justify-center">
                  <span className="-rotate-90 whitespace-nowrap rounded bg-black/60 px-1.5 py-0.5 text-[9px] font-medium text-rose-200">
                    Like / Share
                  </span>
                </div>
                <div className="absolute inset-x-0 bottom-0 h-[22%] border-t border-dashed border-rose-400/70 bg-rose-500/25 flex items-center justify-center">
                  <span className="rounded bg-black/60 px-1.5 py-0.5 text-[9px] font-medium text-rose-200">
                    Reels / TikTok Caption & Nav Bar
                  </span>
                </div>
                <div className="absolute left-[6%] right-[16%] top-[63%] h-[13%] rounded border border-dashed border-emerald-400/90 bg-emerald-500/15 flex items-center justify-center">
                  <span className="rounded bg-black/70 px-2 py-0.5 text-[10px] font-semibold text-emerald-300">
                    Subtitle Safe Zone
                  </span>
                </div>
              </div>
            )}
            {(() => {
              if (subCues.length === 0) return null;
              const activeCue = subCues.find(
                (c) => currentTime >= c.startSecs && currentTime <= c.endSecs
              );
              if (!activeCue) return null;
              const posClass =
                subtitlePosition === "top"
                  ? "top-[10%]"
                  : subtitlePosition === "center"
                  ? "top-1/2 -translate-y-1/2"
                  : subtitlePosition === "bottom"
                  ? "bottom-[6%]"
                  : "top-[69%] -translate-y-1/2";
              const styleClass =
                subtitleStyle === "viral_pill"
                  ? "rounded-xl bg-black/80 px-3.5 py-1.5 text-white font-extrabold shadow-lg"
                  : subtitleStyle === "bold_yellow"
                  ? "px-2 py-0.5 font-extrabold text-amber-300 [text-shadow:0_2px_6px_rgba(0,0,0,0.95),0_0_2px_#000]"
                  : subtitleStyle === "clean_outline"
                  ? "px-2 py-0.5 font-bold text-white [text-shadow:0_2px_6px_rgba(0,0,0,0.95),0_0_2px_#000]"
                  : "rounded bg-black/55 px-2.5 py-1 font-medium text-white";
              const fontPx = Math.max(12, Math.min(28, subtitleSizePercent * 3.6));
              const lines = activeCue.text.split("\n");
              let activeWordIdx = -1;
              if (subtitleKaraoke) {
                const allWords = activeCue.text.split(/\s+/).filter(Boolean);
                const totalChars = allWords.reduce((s, w) => s + Math.max(1, w.length), 0) || 1;
                const cueDur = Math.max(0.1, activeCue.endSecs - activeCue.startSecs);
                const progress = Math.min(1, Math.max(0, (currentTime - activeCue.startSecs) / cueDur));
                let acc = 0;
                for (let i = 0; i < allWords.length; i++) {
                  acc += Math.max(1, allWords[i].length) / totalChars;
                  if (progress <= acc || i === allWords.length - 1) {
                    activeWordIdx = i;
                    break;
                  }
                }
              }
              let wordCounter = 0;
              return (
                <div
                  className={`pointer-events-none absolute inset-x-4 z-20 flex justify-center text-center ${posClass}`}
                >
                  <div
                    className={`max-w-[84%] whitespace-pre-line leading-snug ${styleClass}`}
                    style={{ fontSize: `${fontPx}px` }}
                  >
                    {subtitleKaraoke
                      ? lines.map((line, li) => (
                          <div key={li}>
                            {line
                              .split(/\s+/)
                              .filter(Boolean)
                              .map((word, wi) => {
                                const idx = wordCounter++;
                                const isActive = idx === activeWordIdx;
                                return (
                                  <span
                                    key={wi}
                                    style={isActive ? { color: subtitleAccentHex } : undefined}
                                  >
                                    {wi > 0 ? " " : ""}
                                    {word}
                                  </span>
                                );
                              })}
                          </div>
                        ))
                      : activeCue.text}
                  </div>
                </div>
              );
            })()}
            {progressBarHex && duration > 0 && (
              <div className="pointer-events-none absolute inset-x-0 top-0 z-20 h-1.5 bg-black/25">
                <div
                  className="h-full transition-all duration-75"
                  style={{
                    width: `${Math.min(100, Math.max(0, (currentTime / duration) * 100))}%`,
                    backgroundColor: progressBarHex,
                  }}
                />
              </div>
            )}
            {cropMode && (
              <InteractiveCropOverlay
                crop={cropBox}
                onChange={setCropBox}
                mediaWidth={videoDims.w}
                mediaHeight={videoDims.h}
                aspectLock={cropAspectLock}
                sizeLocked={cropSizeLocked}
                guideMode={cropGuideMode}
                evenAlign={true}
              />
            )}
            {(() => {
              const wmVisible =
                (watermarkStartSecs == null || currentTime >= watermarkStartSecs) &&
                (watermarkEndSecs == null || currentTime <= watermarkEndSecs);
              if (!wmVisible) return null;
              return (
                <>
                  {videoWatermark && (
                    <img
                      src={convertFileSrc(videoWatermark.imagePath)}
                      alt="Video logo watermark"
                      draggable={false}
                      style={{
                        position: "absolute",
                        width: `${Math.min(80, Math.max(3, videoWatermark.scalePercent))}%`,
                        opacity: videoWatermark.opacity,
                        pointerEvents: "none",
                        ...positionToPercent(
                          videoWatermark.position,
                          videoWatermark.customX,
                          videoWatermark.customY
                        ),
                      }}
                    />
                  )}
                  {videoTextWatermark && videoTextWatermark.text.trim() && (
                    videoTextWatermark.tiled ? (
                      <div
                        className="pointer-events-none absolute inset-0 flex flex-wrap items-center justify-around gap-8 overflow-hidden -rotate-30 scale-125"
                        style={{
                          color: videoTextWatermark.color,
                          opacity: videoTextWatermark.opacity * 0.55,
                        }}
                      >
                        {Array.from({ length: 12 }).map((_, idx) => (
                          <span
                            key={idx}
                            className="whitespace-nowrap font-bold"
                            style={{
                              fontSize: `${Math.max(10, videoTextWatermark.fontSizePercent * 3.2)}px`,
                            }}
                          >
                            {videoTextWatermark.text}
                          </span>
                        ))}
                      </div>
                    ) : (
                      <div
                        className="pointer-events-none absolute whitespace-nowrap font-bold drop-shadow-[0_1px_2px_rgba(0,0,0,0.75)]"
                        style={{
                          color: videoTextWatermark.color,
                          opacity: videoTextWatermark.opacity,
                          fontSize: `${Math.max(11, videoTextWatermark.fontSizePercent * 3.5)}px`,
                          ...positionToPercent(
                            videoTextWatermark.position,
                            videoTextWatermark.customX,
                            videoTextWatermark.customY
                          ),
                        }}
                      >
                        {videoTextWatermark.text}
                      </div>
                    )
                  )}
                </>
              );
            })()}
            {videoCaption && videoCaption.trim() && (
              <div className="pointer-events-none absolute inset-x-0 bottom-0 border-t-2 border-indigo-500/90 bg-zinc-950/80 px-3 py-1.5 text-center text-xs font-semibold text-zinc-100">
                {videoCaption}
              </div>
            )}
          </div>
        </div>

        {/* Interactive Visual Trim Controls */}
        <div className="space-y-3 border-t border-zinc-200 bg-zinc-50 p-4 dark:border-zinc-800 dark:bg-zinc-900/80">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={togglePlay}
              className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-indigo-600 text-white shadow-sm transition hover:bg-indigo-500 cursor-pointer"
            >
              {isPlaying ? (
                <Pause className="h-4 w-4" />
              ) : (
                <Play className="h-4 w-4 ml-0.5" />
              )}
            </button>

            <div className="flex-1 space-y-1.5">
              <div className="flex justify-between text-[11px] font-medium text-zinc-500 dark:text-zinc-400">
                <span>Current: {formatDuration(currentTime)}</span>
                <span>Total: {formatDuration(duration)}</span>
              </div>

              {/* Start Trim Slider */}
              <div className="flex items-center gap-2 text-[11px]">
                <span className="w-12 font-semibold text-emerald-600 dark:text-emerald-400">
                  Start
                </span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(duration, 0.1)}
                  step={0.1}
                  value={start}
                  onChange={(e) => {
                    const val = Number(e.target.value);
                    const clamped = Math.min(val, Math.max(0, effectiveEnd - 0.2));
                    setStart(clamped);
                    if (videoRef.current) videoRef.current.currentTime = clamped;
                  }}
                  className="flex-1 accent-emerald-500"
                />
                <span className="w-12 text-right font-mono text-zinc-600 dark:text-zinc-300">
                  {start.toFixed(1)}s
                </span>
              </div>

              {/* End Trim Slider */}
              <div className="flex items-center gap-2 text-[11px]">
                <span className="w-12 font-semibold text-amber-600 dark:text-amber-400">
                  End
                </span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(duration, 0.1)}
                  step={0.1}
                  value={effectiveEnd}
                  onChange={(e) => {
                    const val = Number(e.target.value);
                    const clamped = Math.max(val, Math.min(duration, start + 0.2));
                    setEnd(clamped);
                    if (videoRef.current) videoRef.current.currentTime = clamped;
                  }}
                  className="flex-1 accent-amber-500"
                />
                <span className="w-12 text-right font-mono text-zinc-600 dark:text-zinc-300">
                  {effectiveEnd.toFixed(1)}s
                </span>
              </div>
            </div>
          </div>

          <div className="flex items-center justify-between pt-1">
            {cropMode && onApplyVideoCrop ? (
              <div className="w-full space-y-2.5">
                <CropToolbar
                  crop={cropBox}
                  onChange={setCropBox}
                  mediaWidth={videoDims.w}
                  mediaHeight={videoDims.h}
                  aspectLock={cropAspectLock}
                  onAspectLockChange={setCropAspectLock}
                  sizeLocked={cropSizeLocked}
                  onSizeLockedChange={setCropSizeLocked}
                  guideMode={cropGuideMode}
                  onGuideModeChange={setCropGuideMode}
                  evenAlign={true}
                />
                <div className="flex items-center justify-between">
                  <button
                    type="button"
                    onClick={() => {
                      onApplyVideoCrop(null);
                      setCropMode(false);
                    }}
                    className="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-zinc-500 transition hover:bg-zinc-200/70 hover:text-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-200 cursor-pointer"
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    Clear Video Crop
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      onApplyVideoCrop(cropBox);
                      setCropMode(false);
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-indigo-500 cursor-pointer"
                  >
                    <Crop className="h-3.5 w-3.5" />
                    <Check className="h-3.5 w-3.5" />
                    Apply Video Crop
                  </button>
                </div>
              </div>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() => {
                    setStart(0);
                    setEnd(duration);
                    onApplyTrim(null, null);
                  }}
                  className="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-zinc-500 transition hover:bg-zinc-200/70 hover:text-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-200 cursor-pointer"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Reset Trim
                </button>

                <button
                  type="button"
                  onClick={() => {
                    const s = start > 0.05 ? Number(start.toFixed(2)) : null;
                    const e =
                      duration > 0 && effectiveEnd < duration - 0.05
                        ? Number(effectiveEnd.toFixed(2))
                        : null;
                    onApplyTrim(s, e);
                    onClose();
                  }}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-indigo-500 cursor-pointer"
                >
                  <Scissors className="h-3.5 w-3.5" />
                  <Check className="h-3.5 w-3.5" />
                  Apply Trim Range
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
