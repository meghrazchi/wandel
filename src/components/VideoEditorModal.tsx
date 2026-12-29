import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  ArrowRight,
  Captions,
  Camera,
  Clapperboard,
  Copy,
  Crop,
  Download,
  Film,
  FlipHorizontal2,
  FlipVertical2,
  FolderOpen,
  Grid,
  HelpCircle,
  ImagePlus,
  Keyboard,
  Layers,
  Loader2,
  Magnet,
  Maximize2,
  Merge,
  Mic,
  Music,
  Pause,
  Play,
  Plus,
  Redo2,
  Repeat,
  Rewind,
  RotateCw,
  Save,
  Scissors,
  Search,
  Settings2,
  Shuffle,
  SkipBack,
  SkipForward,
  Sliders,
  Smartphone,
  Snowflake,
  Sparkles,
  Trash2,
  Type,
  Undo2,
  Volume2,
  VolumeX,
  Wand2,
  X,
  ZoomIn,
} from "lucide-react";
import {
  DEFAULT_BRANDING,
  DEFAULT_SETTINGS,
  DetachedAudioResult,
  ExportCodec,
  ExportQuality,
  FileMetadata,
  KenBurnsPreset,
  MediaBinAsset,
  MediaBrandingSettings,
  NormalizedCrop,
  OverlayPosition,
  TimelineAudioTrack,
  TimelineClip,
  TimelineMediaOverlay,
  TimelineOverlay,
  TimelineProgressEvent,
  TimelineProject,
  TimelineRenderResult,
  TimelineTransition,
  TransitionInfo,
  TtsResult,
  VideoColorFilter,
  formatBytes,
} from "../types";
import {
  addAutoCaptions,
  AUTO_CAPTION_ID_PREFIX,
  chooseRulerStep,
  collectSpeechSources,
  computeAudioTrackLiveGain,
  computeExplicitAudioLaneCount,
  computeMediaTimeForClip,
  computeProjectTotalDuration,
  computeTimelineLayout,
  computeZoomScrollLeft,
  effectiveAudioDuration,
  effectiveClipDuration,
  formatTimecode,
  locateTimelinePosition,
  mapCuesToTimeline,
  pxToTime,
  reorderClipsWithTransitions,
  resolveAudioTrackLane,
  snapTimelineTime,
  timeToPx,
  TimelineSpeechSource,
  trimClipRangeAtLocalTime,
  VOICE_EQ_BANDS,
  VOICE_EQ_PRESETS,
} from "../timelineUtils";
import { buildVideoCssFilter } from "../videoFilterPreview";
import { TtsStudioModal } from "./TtsStudioModal";
import { AutoTranscriptPanel } from "./AutoTranscriptPanel";
import {
  CropAspectLock,
  CropGuideMode,
  CropToolbar,
  InteractiveCropOverlay,
} from "./InteractiveCropBox";

interface VideoEditorModalProps {
  initialVideoPaths?: string[];
  onClose: () => void;
  onStatus?: (msg: string) => void;
}

type Selection =
  | { type: "clip"; id: string }
  | { type: "transition"; index: number }
  | { type: "audio"; id: string }
  | { type: "overlay"; id: string }
  | { type: "media_overlay"; id: string }
  | null;

type CropModeKind = "off" | "fill" | "ken_burns_start" | "ken_burns_end";

interface HistorySnapshot {
  clips: TimelineClip[];
  transitions: TimelineTransition[];
  audioTracks: TimelineAudioTrack[];
  overlays: TimelineOverlay[];
  mediaOverlays: TimelineMediaOverlay[];
}

const ASPECT_PRESETS = [
  { label: "1080p 16:9", width: 1920, height: 1080 },
  { label: "4K 16:9", width: 3840, height: 2160 },
  { label: "9:16 Reels/TikTok", width: 1080, height: 1920 },
  { label: "1:1 Square", width: 1080, height: 1080 },
  { label: "4:5 Portrait", width: 1080, height: 1350 },
];

const TRACK_HEADER_W = 44;
const LAYOUT_STORAGE_KEY = "wandel_editor_layout_v1";
const DRAFT_STORAGE_KEY = "wandel_video_editor_draft_v1";

function loadSavedLayout(): { inspectorW: number; previewW: number; timelineH: number } {
  try {
    const raw = localStorage.getItem(LAYOUT_STORAGE_KEY);
    if (raw) {
      const p = JSON.parse(raw);
      return {
        inspectorW: Math.max(220, Math.min(440, Number(p.inspectorW) || 288)),
        previewW: Math.max(320, Math.min(720, Number(p.previewW) || 460)),
        timelineH: Math.max(180, Math.min(540, Number(p.timelineH) || 272)),
      };
    }
  } catch {
    // ignore storage errors
  }
  return { inspectorW: 288, previewW: 460, timelineH: 272 };
}

function makeId(prefix: string): string {
  return `${prefix}_${Math.random().toString(36).slice(2, 9)}`;
}

export function VideoEditorModal({
  initialVideoPaths = [],
  onClose,
  onStatus,
}: VideoEditorModalProps) {
  const [width, setWidth] = useState(1920);
  const [height, setHeight] = useState(1080);
  const [fps, setFps] = useState(30);
  const [codec, setCodec] = useState<ExportCodec>("h264");
  const [quality, setQuality] = useState<ExportQuality>("high");
  const [useHardwareAccel, setUseHardwareAccel] = useState(true);
  const [branding, setBranding] = useState<MediaBrandingSettings>({
    ...DEFAULT_BRANDING,
    customTags: [],
  });

  const [clips, setClips] = useState<TimelineClip[]>([]);
  const [transitions, setTransitions] = useState<TimelineTransition[]>([]);
  const [audioTracks, setAudioTracks] = useState<TimelineAudioTrack[]>([]);
  const [overlays, setOverlays] = useState<TimelineOverlay[]>([]);
  const [mediaOverlays, setMediaOverlays] = useState<TimelineMediaOverlay[]>([]);
  const [transitionCatalog, setTransitionCatalog] = useState<TransitionInfo[]>([]);
  const [transitionSearch, setTransitionSearch] = useState("");
  const [selection, setSelection] = useState<Selection>(null);

  // Undo / Redo stacks
  const [undoStack, setUndoStack] = useState<HistorySnapshot[]>([]);
  const [redoStack, setRedoStack] = useState<HistorySnapshot[]>([]);

  const pushHistory = useCallback(() => {
    setUndoStack((prev) => [
      ...prev.slice(-39),
      { clips, transitions, audioTracks, overlays, mediaOverlays },
    ]);
    setRedoStack([]);
  }, [clips, transitions, audioTracks, overlays, mediaOverlays]);

  const handleUndo = useCallback(() => {
    setUndoStack((prev) => {
      if (prev.length === 0) return prev;
      const last = prev[prev.length - 1];
      setRedoStack((r) => [
        ...r,
        { clips, transitions, audioTracks, overlays, mediaOverlays },
      ]);
      setClips(last.clips);
      setTransitions(last.transitions);
      setAudioTracks(last.audioTracks);
      setOverlays(last.overlays);
      setMediaOverlays(last.mediaOverlays);
      setActiveClipIdx((cur) => Math.max(0, Math.min(cur, Math.max(0, last.clips.length - 1))));
      setClipLocalTime(0);
      return prev.slice(0, -1);
    });
  }, [clips, transitions, audioTracks, overlays, mediaOverlays]);

  const handleRedo = useCallback(() => {
    setRedoStack((prev) => {
      if (prev.length === 0) return prev;
      const next = prev[prev.length - 1];
      setUndoStack((u) => [
        ...u,
        { clips, transitions, audioTracks, overlays, mediaOverlays },
      ]);
      setClips(next.clips);
      setTransitions(next.transitions);
      setAudioTracks(next.audioTracks);
      setOverlays(next.overlays);
      setMediaOverlays(next.mediaOverlays);
      setActiveClipIdx((cur) => Math.max(0, Math.min(cur, Math.max(0, next.clips.length - 1))));
      setClipLocalTime(0);
      return prev.slice(0, -1);
    });
  }, [clips, transitions, audioTracks, overlays, mediaOverlays]);

  // Live preview & precision timeline state
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const audioRefs = useRef<Record<string, HTMLAudioElement | null>>({});
  const mediaOverlayVideoRefs = useRef<Record<string, HTMLVideoElement | null>>({});
  const timelineScrollRef = useRef<HTMLDivElement | null>(null);
  const rulerRef = useRef<HTMLDivElement | null>(null);
  const scrubbingRef = useRef(false);
  const didDragRef = useRef(false);
  const pendingSeekRef = useRef<{ clipId: string; mediaTime: number; expiresAt: number } | null>(
    null
  );
  // Web Audio API live 5-band Voice Equalizer + 32-bar real-time spectrum analyzer
  const audioCtxRef = useRef<AudioContext | null>(null);
  const analyserRef = useRef<AnalyserNode | null>(null);
  const audioNodeMapRef = useRef<
    Record<string, { filters: BiquadFilterNode[] }>
  >({});
  const eqCanvasRef = useRef<HTMLCanvasElement | null>(null);

  const [pxPerSec, setPxPerSec] = useState(52);
  const [hoverTime, setHoverTime] = useState<number | null>(null);
  const [activeClipIdx, setActiveClipIdx] = useState(0);
  const [clipLocalTime, setClipLocalTime] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [activeTransitionStyle, setActiveTransitionStyle] = useState<string | null>(null);
  const [snapEnabled, setSnapEnabled] = useState(true);
  const [showSafeZone, setShowSafeZone] = useState(false);
  const [selectedAudioIds, setSelectedAudioIds] = useState<string[]>([]);
  const [soloAudioId, setSoloAudioId] = useState<string | null>(null);
  const [minAudioLanes, setMinAudioLanes] = useState(2);
  const [mutedAudioLanes, setMutedAudioLanes] = useState<Set<number>>(() => new Set());
  const [dragReorderClipIdx, setDragReorderClipIdx] = useState<number | null>(null);
  const [mediaBin, setMediaBin] = useState<MediaBinAsset[]>([]);
  const [mediaBinFilter, setMediaBinFilter] = useState<"all" | "video" | "image" | "audio">("all");
  const [mediaBinSearch, setMediaBinSearch] = useState("");
  const [draggingBinAssetId, setDraggingBinAssetId] = useState<string | null>(null);
  const [dropTargetLane, setDropTargetLane] = useState<"v1" | "v2" | number | null>(null);
  const [dropTargetTime, setDropTargetTime] = useState<number | null>(null);
  const [audioDragBadge, setAudioDragBadge] = useState<{
    x: number;
    y: number;
    text: string;
  } | null>(null);
  const [showShortcutsHelp, setShowShortcutsHelp] = useState(false);
  const [showTtsVoiceover, setShowTtsVoiceover] = useState(false);
  /** Speech found on the timeline when Auto Captions was opened (null = closed). */
  const [autoCaptionSources, setAutoCaptionSources] = useState<TimelineSpeechSource[] | null>(null);
  const [replaceAutoCaptions, setReplaceAutoCaptions] = useState(true);

  // Movable workspace & timeline dividers (persisted)
  const initialLayout = useMemo(() => loadSavedLayout(), []);
  const [inspectorWidth, setInspectorWidth] = useState(initialLayout.inspectorW);
  const [previewWidth, setPreviewWidth] = useState(initialLayout.previewW);
  const [timelineHeight, setTimelineHeight] = useState(initialLayout.timelineH);
  const dividerDragRef = useRef<
    | null
    | { kind: "left" | "right" | "timeline"; startPos: number; origSize: number }
  >(null);

  // Video Preview Control Menu state
  const [previewMenuOpen, setPreviewMenuOpen] = useState(false);
  const [previewSpeed, setPreviewSpeed] = useState<number>(1);
  const [previewLoop, setPreviewLoop] = useState(false);
  const [previewFitMode, setPreviewFitMode] = useState<"contain" | "cover">("contain");
  const [previewMuted, setPreviewMuted] = useState(false);
  const [previewShowV2, setPreviewShowV2] = useState(true);
  const [previewShowT1, setPreviewShowT1] = useState(true);
  const [previewShowGrid, setPreviewShowGrid] = useState(false);

  // Auto-save draft recovery banner
  const [recoverableDraft, setRecoverableDraft] = useState<TimelineProject | null>(() => {
    if (initialVideoPaths.length > 0) return null;
    try {
      const raw = localStorage.getItem(DRAFT_STORAGE_KEY);
      if (!raw) return null;
      const parsed = JSON.parse(raw) as TimelineProject;
      if (parsed && ((parsed.clips?.length ?? 0) > 0 || (parsed.audioTracks?.length ?? 0) > 0)) {
        return parsed;
      }
    } catch {
      // ignore
    }
    return null;
  });

  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    timeSecs: number;
    target: Selection;
  } | null>(null);

  // Flexible direct-drag crop studio state
  const [cropMode, setCropMode] = useState<CropModeKind>("off");
  const [cropAspectLock, setCropAspectLock] = useState<CropAspectLock>("free");
  const [cropSizeLocked, setCropSizeLocked] = useState(false);
  const [cropGuideMode, setCropGuideMode] = useState<CropGuideMode>("thirds");

  // Direct-drag timeline edge trim / slide state across V1, V2, A1, and T1
  const dragOpRef = useRef<
    | null
    | { kind: "clip_left"; id: string; startX: number; origIn: number; origOut: number; srcDur: number }
    | { kind: "clip_right"; id: string; startX: number; origIn: number; origOut: number; srcDur: number; isStill: boolean; origDur: number }
    | { kind: "audio_move"; id: string; startX: number; startY: number; origStart: number; origLane: number }
    | { kind: "audio_left"; id: string; startX: number; origIn: number; origOut: number; origStart: number; srcDur: number }
    | { kind: "audio_right"; id: string; startX: number; origIn: number; origOut: number; srcDur: number }
    | { kind: "audio_fade_in"; id: string; startX: number; origFade: number; clipLen: number }
    | { kind: "audio_fade_out"; id: string; startX: number; origFade: number; clipLen: number }
    | { kind: "audio_vol"; id: string; startY: number; origVol: number }
    | { kind: "overlay_move"; id: string; startX: number; origStart: number; origEnd: number }
    | { kind: "overlay_left"; id: string; startX: number; origStart: number; origEnd: number }
    | { kind: "overlay_right"; id: string; startX: number; origStart: number; origEnd: number }
    | { kind: "media_overlay_move"; id: string; startX: number; origStart: number; origEnd: number }
    | { kind: "media_overlay_left"; id: string; startX: number; origStart: number; origEnd: number }
    | { kind: "media_overlay_right"; id: string; startX: number; origStart: number; origEnd: number }
  >(null);

  // Export & status
  const [exporting, setExporting] = useState(false);
  const [exportPercent, setExportPercent] = useState(0);
  const [exportStage, setExportStage] = useState("");
  const [busyMsg, setBusyMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Persist workspace divider sizes
  useEffect(() => {
    try {
      localStorage.setItem(
        LAYOUT_STORAGE_KEY,
        JSON.stringify({
          inspectorW: inspectorWidth,
          previewW: previewWidth,
          timelineH: timelineHeight,
        })
      );
    } catch {
      // ignore
    }
  }, [inspectorWidth, previewWidth, timelineHeight]);

  // Global divider drag listener
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      const d = dividerDragRef.current;
      if (!d) return;
      if (d.kind === "left") {
        setInspectorWidth(Math.max(220, Math.min(440, d.origSize + (e.clientX - d.startPos))));
      } else if (d.kind === "right") {
        setPreviewWidth(Math.max(320, Math.min(720, d.origSize - (e.clientX - d.startPos))));
      } else if (d.kind === "timeline") {
        const maxH = Math.max(360, Math.floor(window.innerHeight * 0.65));
        setTimelineHeight(Math.max(180, Math.min(maxH, d.origSize - (e.clientY - d.startPos))));
      }
    };
    const onUp = () => {
      dividerDragRef.current = null;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, []);

  // Auto-save lightweight project draft to localStorage for crash/close recovery
  useEffect(() => {
    if (clips.length === 0 && audioTracks.length === 0) return;
    const timer = window.setTimeout(() => {
      try {
        const draft: TimelineProject = {
          width,
          height,
          fps,
          codec,
          quality,
          useHardwareAccel,
          clips,
          transitions,
          audioTracks,
          overlays,
          mediaOverlays,
          branding,
        };
        localStorage.setItem(DRAFT_STORAGE_KEY, JSON.stringify(draft));
      } catch {
        // ignore quota errors
      }
    }, 600);
    return () => window.clearTimeout(timer);
  }, [
    width,
    height,
    fps,
    codec,
    quality,
    useHardwareAccel,
    clips,
    transitions,
    audioTracks,
    overlays,
    mediaOverlays,
    branding,
  ]);

  // Clean up all media elements & AudioContext on modal unmount (zero leaked audio)
  useEffect(() => {
    const audioMap = audioRefs.current;
    const mediaMap = mediaOverlayVideoRefs.current;
    return () => {
      videoRef.current?.pause();
      for (const el of Object.values(audioMap)) {
        el?.pause();
      }
      for (const el of Object.values(mediaMap)) {
        el?.pause();
      }
      if (audioCtxRef.current && audioCtxRef.current.state !== "closed") {
        void audioCtxRef.current.close().catch(() => {});
      }
    };
  }, []);

  // Cmd/Ctrl + Scroll Wheel cursor-centered timeline zoom (12..220 px/s)
  useEffect(() => {
    const el = timelineScrollRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      const cursorOffsetX = e.clientX - rect.left;
      const factor = e.deltaY < 0 ? 1.14 : 0.88;
      setPxPerSec((oldPps) => {
        const nextPps = Math.max(12, Math.min(220, Math.round(oldPps * factor)));
        if (nextPps !== oldPps) {
          const nextScroll = computeZoomScrollLeft(
            oldPps,
            nextPps,
            el.scrollLeft,
            cursorOffsetX,
            TRACK_HEADER_W
          );
          window.requestAnimationFrame(() => {
            el.scrollLeft = nextScroll;
          });
        }
        return nextPps;
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  // Native OS drag-and-drop (Finder/Explorer -> Media Grid)
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void getCurrentWebview()
      .onDragDropEvent(async (ev) => {
        if (ev.payload.type !== "drop") return;
        const droppedPaths = ev.payload.paths;
        if (!droppedPaths || droppedPaths.length === 0) return;
        try {
          const metas = await invoke<FileMetadata[]>("inspect_paths", {
            paths: droppedPaths,
          });
          if (metas.length === 0) return;
          setMediaBin((prev) => {
            const existing = new Set(prev.map((a) => a.path));
            const added: MediaBinAsset[] = metas
              .filter(
                (m) =>
                  (m.mediaKind === "video" ||
                    m.mediaKind === "image" ||
                    m.mediaKind === "audio") &&
                  !existing.has(m.path)
              )
              .map((m) => ({
                id: makeId("bin"),
                kind:
                  m.mediaKind === "image"
                    ? "image"
                    : m.mediaKind === "audio"
                    ? "audio"
                    : "video",
                path: m.path,
                fileName: m.fileName,
                durationSecs: m.durationSecs ?? undefined,
                sizeBytes: m.sizeBytes,
                thumbnailDataUrl: m.thumbnailDataUrl,
              }));
            return [...prev, ...added];
          });
          setNotice(
            `Dropped ${metas.length} file(s) into Media Grid! Click + or drag onto any timeline line.`
          );
        } catch {
          // ignore non-media drops
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    invoke<TransitionInfo[]>("list_video_transitions")
      .then(setTransitionCatalog)
      .catch(() => {});
  }, []);

  const layout = useMemo(
    () => computeTimelineLayout(clips, transitions),
    [clips, transitions]
  );

  const activeClip = clips[activeClipIdx] ?? null;
  const timelinePlayhead =
    (layout.items[activeClipIdx]?.startSecs ?? 0) + clipLocalTime;

  const snapAnchors = useMemo(() => {
    const pts = [0, timelinePlayhead];
    for (const it of layout.items) {
      pts.push(it.startSecs, it.endSecs);
    }
    return pts;
  }, [layout.items, timelinePlayhead]);

  const triggerTransitionPreview = useCallback((idx: number) => {
    const tr = transitions[idx];
    const kind = tr && tr.kind !== "none" ? tr.kind : "dissolve";
    setActiveTransitionStyle(kind);
    window.setTimeout(() => setActiveTransitionStyle(null), 280);
  }, [transitions]);

  const explicitAudioLaneCount = useMemo(
    () => computeExplicitAudioLaneCount(audioTracks, minAudioLanes),
    [audioTracks, minAudioLanes]
  );
  const projectTotalSecs = useMemo(
    () => computeProjectTotalDuration(layout.totalSecs, audioTracks),
    [layout.totalSecs, audioTracks]
  );

  // Connect an HTMLAudioElement into the shared Web Audio 5-band Voice EQ + Spectrum Analyser graph
  const ensureAudioEqGraph = useCallback((track: TimelineAudioTrack, el: HTMLAudioElement) => {
    try {
      if (!audioCtxRef.current) {
        const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
        if (!AudioCtx) return;
        const ctx = new AudioCtx();
        const analyser = ctx.createAnalyser();
        analyser.fftSize = 128;
        analyser.smoothingTimeConstant = 0.78;
        analyser.connect(ctx.destination);
        audioCtxRef.current = ctx;
        analyserRef.current = analyser;
      }
      const ctx = audioCtxRef.current;
      const analyser = analyserRef.current;
      if (!ctx || !analyser) return;
      if (ctx.state === "suspended") {
        void ctx.resume().catch(() => {});
      }
      let entry = audioNodeMapRef.current[track.id];
      if (!entry) {
        const src = ctx.createMediaElementSource(el);
        const filters = VOICE_EQ_BANDS.map((band, idx) => {
          const f = ctx.createBiquadFilter();
          f.type = idx === 0 ? "lowshelf" : idx === VOICE_EQ_BANDS.length - 1 ? "highshelf" : "peaking";
          f.frequency.value = band.freq;
          f.Q.value = 1.0;
          f.gain.value = track.eqBands?.[idx] ?? 0;
          return f;
        });
        let node: AudioNode = src;
        for (const f of filters) {
          node.connect(f);
          node = f;
        }
        node.connect(analyser);
        entry = { filters };
        audioNodeMapRef.current[track.id] = entry;
      } else {
        entry.filters.forEach((f, idx) => {
          f.gain.value = track.eqBands?.[idx] ?? 0;
        });
      }
    } catch {
      // Fallback safely to native <audio> playback if Web Audio is restricted
    }
  }, []);

  // Keep live Web Audio EQ filter gains synced when user adjusts sliders/presets
  useEffect(() => {
    for (const at of audioTracks) {
      const entry = audioNodeMapRef.current[at.id];
      if (!entry) continue;
      entry.filters.forEach((f, idx) => {
        f.gain.value = at.eqBands?.[idx] ?? 0;
      });
    }
  }, [audioTracks]);

  // Animate 32-bar real-time Voice Equalizer Spectrum canvas while playing
  useEffect(() => {
    let rafId = 0;
    const draw = () => {
      const canvas = eqCanvasRef.current;
      if (canvas) {
        const ctx2d = canvas.getContext("2d");
        if (ctx2d) {
          const w = canvas.width;
          const h = canvas.height;
          ctx2d.clearRect(0, 0, w, h);
          const analyser = analyserRef.current;
          const bars = 32;
          const gap = 2;
          const barW = Math.max(2, (w - gap * (bars - 1)) / bars);
          const data = new Uint8Array(analyser ? analyser.frequencyBinCount : bars);
          if (analyser && isPlaying) {
            analyser.getByteFrequencyData(data);
          }
          for (let i = 0; i < bars; i++) {
            const raw = isPlaying ? (data[i] ?? 0) / 255 : 0.08;
            const amp = Math.max(0.08, raw);
            const barH = Math.max(3, amp * (h - 2));
            const x = i * (barW + gap);
            const y = h - barH;
            ctx2d.fillStyle =
              amp > 0.72 ? "#f59e0b" : amp > 0.42 ? "#22d3ee" : "#10b981";
            ctx2d.fillRect(x, y, barW, barH);
          }
        }
      }
      if (isPlaying) {
        rafId = window.requestAnimationFrame(draw);
      }
    };
    draw();
    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
    };
  }, [isPlaying, audioTracks.length]);

  // Synchronizes ALL Track A1..An audio strips AND Track V2 B-Roll video overlays simultaneously
  const syncAllAuxiliaryMedia = useCallback(
    (playheadSecs: number, shouldPlay: boolean, forceSeek = false) => {
      const mainHasAudio = Boolean(
        activeClip && activeClip.kind === "video" && !activeClip.muted && activeClip.volume > 0.05
      );
      for (const at of audioTracks) {
        const el = audioRefs.current[at.id];
        if (!el) continue;
        const isMutedBySolo = soloAudioId !== null && soloAudioId !== at.id;
        const isMutedByLane = mutedAudioLanes.has(resolveAudioTrackLane(at));
        const effectiveMuted = previewMuted || Boolean(at.muted) || isMutedBySolo || isMutedByLane;
        el.muted = effectiveMuted;
        el.playbackRate = previewSpeed;
        const dur = effectiveAudioDuration(at);
        const endT = at.startAtSecs + dur;
        const inRange = playheadSecs >= at.startAtSecs - 0.02 && playheadSecs < endT;
        el.volume = effectiveMuted
          ? 0
          : computeAudioTrackLiveGain(
              at.volume,
              Math.max(0, playheadSecs - at.startAtSecs),
              dur,
              at.fadeInSecs,
              at.fadeOutSecs,
              Boolean(at.duckUnderVideo),
              mainHasAudio
            );
        if (inRange) {
          const desired = Math.max(0, at.trimInSecs + Math.max(0, playheadSecs - at.startAtSecs));
          if (forceSeek || Math.abs(el.currentTime - desired) > 0.18) {
            try {
              el.currentTime = desired;
            } catch {
              // ignore before metadata loaded
            }
          }
          if (shouldPlay && !effectiveMuted) {
            ensureAudioEqGraph(at, el);
            if (el.paused) void el.play().catch(() => {});
          } else if (!el.paused) {
            el.pause();
          }
        } else if (!el.paused) {
          el.pause();
        }
      }

      for (const mo of mediaOverlays) {
        if (mo.kind !== "video") continue;
        const vel = mediaOverlayVideoRefs.current[mo.id];
        if (!vel) continue;
        const inRange = playheadSecs >= mo.startSecs && playheadSecs <= mo.endSecs;
        vel.muted = previewMuted || mo.muted;
        vel.playbackRate = previewSpeed;
        if (inRange) {
          const desired = Math.max(0, playheadSecs - mo.startSecs);
          if (forceSeek || Math.abs(vel.currentTime - desired) > 0.18) {
            try {
              vel.currentTime = desired;
            } catch {
              // ignore
            }
          }
          if (shouldPlay) {
            if (vel.paused) void vel.play().catch(() => {});
          } else if (!vel.paused) {
            vel.pause();
          }
        } else if (!vel.paused) {
          vel.pause();
        }
      }
    },
    [audioTracks, mediaOverlays, activeClip, soloAudioId, mutedAudioLanes, previewMuted, previewSpeed, ensureAudioEqGraph]
  );

  const seekToTimelineTime = useCallback(
    (targetSecs: number) => {
      const clamped = Math.max(0, Math.min(projectTotalSecs, targetSecs));
      const { clipIndex, localSecs } = locateTimelinePosition(layout.items, clamped);
      const targetClip = clips[clipIndex];
      const sameClip = clipIndex === activeClipIdx;
      setActiveClipIdx(clipIndex);
      setClipLocalTime(localSecs);
      if (targetClip && targetClip.kind === "video") {
        const mediaTime = computeMediaTimeForClip(targetClip, localSecs);
        pendingSeekRef.current = {
          clipId: targetClip.id,
          mediaTime,
          expiresAt: performance.now() + 350,
        };
        if (sameClip && videoRef.current) {
          try {
            videoRef.current.currentTime = mediaTime;
          } catch {
            // ignore if metadata not yet loaded
          }
        }
      } else {
        pendingSeekRef.current = null;
      }
      syncAllAuxiliaryMedia(clamped, isPlaying, true);
    },
    [projectTotalSecs, layout, clips, activeClipIdx, isPlaying, syncAllAuxiliaryMedia]
  );

  const addMediaFiles = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return;
    setBusyMsg(`Loading ${paths.length} clip(s)...`);
    setError(null);
    try {
      const metas = await invoke<FileMetadata[]>("inspect_paths", { paths });
      // Also register all imported media into the Middle Media Bin Grid
      setMediaBin((prev) => {
        const existing = new Set(prev.map((a) => a.path));
        const added: MediaBinAsset[] = metas
          .filter(
            (m) =>
              (m.mediaKind === "video" || m.mediaKind === "image" || m.mediaKind === "audio") &&
              !existing.has(m.path)
          )
          .map((m) => ({
            id: makeId("bin"),
            kind: m.mediaKind === "image" ? "image" : m.mediaKind === "audio" ? "audio" : "video",
            path: m.path,
            fileName: m.fileName,
            durationSecs: m.durationSecs ?? undefined,
            sizeBytes: m.sizeBytes,
            thumbnailDataUrl: m.thumbnailDataUrl,
          }));
        return [...prev, ...added];
      });
      const newClips: TimelineClip[] = metas
        .filter((m) => m.mediaKind === "video" || m.mediaKind === "image")
        .map((m) => ({
          id: makeId("clip"),
          kind: m.mediaKind === "image" ? "image" : "video",
          path: m.path,
          fileName: m.fileName,
          inSecs: 0,
          outSecs: m.durationSecs ?? 0,
          durationSecs: m.mediaKind === "image" ? 3.5 : m.durationSecs ?? 5,
          sourceDurationSecs: m.durationSecs ?? 5,
          speed: 1,
          volume: 1,
          muted: false,
          crop: null,
          rotate: 0,
          flipH: false,
          flipV: false,
          colorFilter: "none",
          brightness: 0,
          contrast: 1,
          saturation: 1,
          vignette: false,
          kenBurns: m.mediaKind === "image" ? "zoom_in" : "none",
          kenBurnsStart: null,
          kenBurnsEnd: null,
          filmstripUrl: m.thumbnailDataUrl,
        }));

      if (newClips.length === 0) return;

      setClips((prev) => {
        const merged = [...prev, ...newClips];
        setTransitions((prevT) => {
          const needed = Math.max(0, merged.length - 1);
          const next = [...prevT];
          while (next.length < needed) {
            next.push({ kind: "dissolve", durationSecs: 0.75 });
          }
          return next.slice(0, needed);
        });
        if (prev.length === 0 && newClips[0]) {
          setSelection({ type: "clip", id: newClips[0].id });
          setActiveClipIdx(0);
        }
        return merged;
      });

      // Generate high-density 10-frame continuous small-video filmstrips in background
      for (const nc of newClips) {
        if (nc.kind === "video") {
          invoke<string>("generate_clip_filmstrip", { videoPath: nc.path, frames: 10 })
            .then((url) => {
              setClips((prev) =>
                prev.map((c) => (c.id === nc.id ? { ...c, filmstripUrl: url } : c))
              );
            })
            .catch(() => {});
        }
      }
    } catch (err) {
      setError(`Failed to inspect clips: ${String(err)}`);
    } finally {
      setBusyMsg(null);
    }
  }, []);

  useEffect(() => {
    if (initialVideoPaths.length > 0) {
      void addMediaFiles(initialVideoPaths);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Sync video element properties (including Preview Control Menu speed & master mute)
  useEffect(() => {
    const v = videoRef.current;
    if (!v || !activeClip || activeClip.kind !== "video") return;
    v.playbackRate = Math.min(4, Math.max(0.25, (activeClip.speed || 1) * previewSpeed));
    v.muted = previewMuted || activeClip.muted;
    v.volume = Math.min(1, Math.max(0, activeClip.volume));
  }, [activeClip, previewSpeed, previewMuted]);

  // Audio-only timeline playback clock when no V1 clips exist yet
  useEffect(() => {
    if (!isPlaying || clips.length > 0 || audioTracks.length === 0) return;
    let lastTs = performance.now();
    let rafId = 0;
    const tick = (now: number) => {
      const dt = ((now - lastTs) / 1000) * previewSpeed;
      lastTs = now;
      setClipLocalTime((prev) => {
        const next = prev + dt;
        if (next >= projectTotalSecs) {
          if (previewLoop) {
            syncAllAuxiliaryMedia(0, true, true);
            return 0;
          }
          setIsPlaying(false);
          syncAllAuxiliaryMedia(projectTotalSecs, false, false);
          return projectTotalSecs;
        }
        syncAllAuxiliaryMedia(next, true, false);
        return next;
      });
      rafId = window.requestAnimationFrame(tick);
    };
    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [isPlaying, clips.length, audioTracks.length, previewSpeed, previewLoop, projectTotalSecs, syncAllAuxiliaryMedia]);

  // Auto-advance still images & title cards during playback
  useEffect(() => {
    if (!isPlaying || !activeClip || activeClip.kind === "video") return;
    const dur = effectiveClipDuration(activeClip);
    const id = window.setInterval(() => {
      setClipLocalTime((prev) => {
        const next = prev + 0.05;
        if (next >= dur) {
          if (activeClipIdx + 1 < clips.length) {
            triggerTransitionPreview(activeClipIdx);
            setActiveClipIdx((idx) => idx + 1);
            return 0;
          } else {
            setIsPlaying(false);
            return 0;
          }
        }
        return next;
      });
    }, 50);
    return () => window.clearInterval(id);
  }, [isPlaying, activeClip, activeClipIdx, clips.length, triggerTransitionPreview]);

  // 60fps requestAnimationFrame playhead & multi-track audio synchronization during playback
  useEffect(() => {
    if (!isPlaying || !activeClip || activeClip.kind !== "video") return;
    let rafId = 0;
    const tick = () => {
      const v = videoRef.current;
      if (v && !scrubbingRef.current) {
        const pending = pendingSeekRef.current;
        const seeking = pending && performance.now() < pending.expiresAt;
        if (!seeking) {
          const startT = activeClip.inSecs || 0;
          const endT =
            activeClip.outSecs > startT + 0.05
              ? activeClip.outSecs
              : activeClip.sourceDurationSecs || v.duration || 0;
          const local = Math.max(0, (v.currentTime - startT) / Math.max(0.25, activeClip.speed || 1));
          setClipLocalTime(local);
          const absTime = (layout.items[activeClipIdx]?.startSecs ?? 0) + local;
          syncAllAuxiliaryMedia(absTime, true, false);
          if (endT > 0 && v.currentTime >= endT - 0.03) {
            if (activeClipIdx + 1 < clips.length) {
              pendingSeekRef.current = null;
              triggerTransitionPreview(activeClipIdx);
              setActiveClipIdx((idx) => idx + 1);
              setClipLocalTime(0);
              return;
            } else {
              if (previewLoop) {
                pendingSeekRef.current = null;
                setActiveClipIdx(0);
                setClipLocalTime(0);
                if (clips.length === 1 && videoRef.current) {
                  videoRef.current.currentTime = clips[0].inSecs || 0;
                  void videoRef.current.play().catch(() => {});
                }
                syncAllAuxiliaryMedia(0, true, true);
                return;
              }
              v.pause();
              setIsPlaying(false);
              syncAllAuxiliaryMedia(absTime, false, false);
              return;
            }
          }
        }
      }
      rafId = window.requestAnimationFrame(tick);
    };
    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [
    isPlaying,
    activeClip,
    activeClipIdx,
    clips.length,
    layout.items,
    syncAllAuxiliaryMedia,
    triggerTransitionPreview,
  ]);

  // Keep auxiliary audio/B-Roll synced whenever playhead or tracks change
  useEffect(() => {
    syncAllAuxiliaryMedia(timelinePlayhead, isPlaying, false);
  }, [isPlaying, timelinePlayhead, syncAllAuxiliaryMedia]);

  // Global pointer handlers for ruler/playhead scrubbing + direct-drag timeline edge trim & slide
  useEffect(() => {
    const snapThresh = 10 / Math.max(10, pxPerSec);
    const onMove = (e: PointerEvent) => {
      if (scrubbingRef.current && rulerRef.current) {
        const rect = rulerRef.current.getBoundingClientRect();
        const x = Math.max(0, e.clientX - rect.left);
        const rawT = pxToTime(x, pxPerSec);
        setHoverTime(rawT);
        seekToTimelineTime(rawT);
        return;
      }
      const op = dragOpRef.current;
      if (!op) return;
      if (op.kind === "audio_vol") {
        const dy = op.startY - e.clientY;
        if (Math.abs(dy) > 3) didDragRef.current = true;
        const nextVol = Math.max(0, Math.min(2, op.origVol + dy / 28));
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id ? { ...a, volume: Number(nextVol.toFixed(2)) } : a
          )
        );
        return;
      }
      const dx = e.clientX - op.startX;
      if (Math.abs(dx) > 3) didDragRef.current = true;
      const dt = dx / Math.max(10, pxPerSec);

      if (op.kind === "clip_left") {
        const nextIn = Math.max(0, Math.min(op.origOut - 0.2, op.origIn + dt));
        setClips((prev) =>
          prev.map((c) => (c.id === op.id ? { ...c, inSecs: Number(nextIn.toFixed(2)) } : c))
        );
        if (videoRef.current) videoRef.current.currentTime = nextIn;
      } else if (op.kind === "clip_right") {
        if (op.isStill) {
          const nextDur = Math.max(0.5, Math.min(30, op.origDur + dt));
          setClips((prev) =>
            prev.map((c) =>
              c.id === op.id ? { ...c, durationSecs: Number(nextDur.toFixed(2)) } : c
            )
          );
        } else {
          const nextOut = Math.max(op.origIn + 0.2, Math.min(op.srcDur, op.origOut + dt));
          setClips((prev) =>
            prev.map((c) => (c.id === op.id ? { ...c, outSecs: Number(nextOut.toFixed(2)) } : c))
          );
          if (videoRef.current) videoRef.current.currentTime = nextOut;
        }
      } else if (op.kind === "audio_move") {
        const dy = e.clientY - op.startY;
        if (Math.abs(dy) > 3) didDragRef.current = true;
        const nextStart = snapTimelineTime(
          Math.max(0, op.origStart + dt),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        const laneDelta = Math.round(dy / 64);
        const nextLane = Math.max(
          0,
          Math.min(explicitAudioLaneCount - 1, op.origLane + laneDelta)
        );
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id
              ? {
                  ...a,
                  startAtSecs: Number(nextStart.toFixed(2)),
                  laneIndex: nextLane,
                }
              : a
          )
        );
        setAudioDragBadge({
          x: e.clientX + 12,
          y: e.clientY - 24,
          text: `${nextLane === 0 ? "A1*" : `A${nextLane + 1}`} · ${formatTimecode(nextStart)}`,
        });
      } else if (op.kind === "audio_left") {
        const clampedDt = Math.max(-op.origIn, Math.min(op.origOut - op.origIn - 0.2, dt));
        const nextIn = Math.max(0, op.origIn + clampedDt);
        const nextStart = Math.max(0, op.origStart + clampedDt);
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id
              ? {
                  ...a,
                  trimInSecs: Number(nextIn.toFixed(2)),
                  startAtSecs: Number(nextStart.toFixed(2)),
                }
              : a
          )
        );
      } else if (op.kind === "audio_right") {
        const nextOut = Math.max(op.origIn + 0.2, Math.min(op.srcDur, op.origOut + dt));
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id ? { ...a, trimOutSecs: Number(nextOut.toFixed(2)) } : a
          )
        );
      } else if (op.kind === "audio_fade_in") {
        const nextFade = Math.max(0, Math.min(Math.min(5, op.clipLen * 0.8), op.origFade + dt));
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id ? { ...a, fadeInSecs: Number(nextFade.toFixed(2)) } : a
          )
        );
      } else if (op.kind === "audio_fade_out") {
        const nextFade = Math.max(0, Math.min(Math.min(5, op.clipLen * 0.8), op.origFade - dt));
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id ? { ...a, fadeOutSecs: Number(nextFade.toFixed(2)) } : a
          )
        );
      } else if (op.kind === "overlay_move") {
        const len = Math.max(0.3, op.origEnd - op.origStart);
        const nextStart = snapTimelineTime(
          Math.max(0, op.origStart + dt),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        setOverlays((prev) =>
          prev.map((o) =>
            o.id === op.id
              ? {
                  ...o,
                  startSecs: Number(nextStart.toFixed(2)),
                  endSecs: Number((nextStart + len).toFixed(2)),
                }
              : o
          )
        );
      } else if (op.kind === "overlay_left") {
        const nextStart = snapTimelineTime(
          Math.max(0, Math.min(op.origEnd - 0.3, op.origStart + dt)),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        setOverlays((prev) =>
          prev.map((o) =>
            o.id === op.id ? { ...o, startSecs: Number(nextStart.toFixed(2)) } : o
          )
        );
      } else if (op.kind === "overlay_right") {
        const nextEnd = snapTimelineTime(
          Math.max(op.origStart + 0.3, op.origEnd + dt),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        setOverlays((prev) =>
          prev.map((o) =>
            o.id === op.id ? { ...o, endSecs: Number(nextEnd.toFixed(2)) } : o
          )
        );
      } else if (op.kind === "media_overlay_move") {
        const len = Math.max(0.3, op.origEnd - op.origStart);
        const nextStart = snapTimelineTime(
          Math.max(0, op.origStart + dt),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        setMediaOverlays((prev) =>
          prev.map((m) =>
            m.id === op.id
              ? {
                  ...m,
                  startSecs: Number(nextStart.toFixed(2)),
                  endSecs: Number((nextStart + len).toFixed(2)),
                }
              : m
          )
        );
      } else if (op.kind === "media_overlay_left") {
        const nextStart = snapTimelineTime(
          Math.max(0, Math.min(op.origEnd - 0.3, op.origStart + dt)),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        setMediaOverlays((prev) =>
          prev.map((m) =>
            m.id === op.id ? { ...m, startSecs: Number(nextStart.toFixed(2)) } : m
          )
        );
      } else if (op.kind === "media_overlay_right") {
        const nextEnd = snapTimelineTime(
          Math.max(op.origStart + 0.3, op.origEnd + dt),
          snapAnchors,
          snapThresh,
          snapEnabled
        );
        setMediaOverlays((prev) =>
          prev.map((m) =>
            m.id === op.id ? { ...m, endSecs: Number(nextEnd.toFixed(2)) } : m
          )
        );
      }
    };
    const onUp = () => {
      dragOpRef.current = null;
      scrubbingRef.current = false;
      setAudioDragBadge(null);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [pxPerSec, snapAnchors, snapEnabled, explicitAudioLaneCount, seekToTimelineTime]);

  const togglePlay = useCallback(() => {
    if (clips.length === 0 && audioTracks.length === 0) return;
    if (isPlaying) {
      videoRef.current?.pause();
      syncAllAuxiliaryMedia(timelinePlayhead, false, false);
      setIsPlaying(false);
    } else {
      // If playhead is at the end, rewind cleanly to 00:00 before playing
      let startPlayhead = timelinePlayhead;
      if (projectTotalSecs > 0.1 && timelinePlayhead >= projectTotalSecs - 0.08) {
        startPlayhead = 0;
        pendingSeekRef.current = null;
        setActiveClipIdx(0);
        setClipLocalTime(0);
        if (clips[0]?.kind === "video" && videoRef.current) {
          videoRef.current.currentTime = clips[0].inSecs || 0;
        }
      }
      setIsPlaying(true);
      if (activeClip?.kind === "video" && videoRef.current) {
        const startT = activeClip.inSecs || 0;
        const endT =
          activeClip.outSecs > startT + 0.05
            ? activeClip.outSecs
            : activeClip.sourceDurationSecs || videoRef.current.duration || 0;
        if (
          startPlayhead === 0 ||
          videoRef.current.currentTime < startT ||
          (endT > 0 && videoRef.current.currentTime >= endT - 0.05)
        ) {
          videoRef.current.currentTime = startT;
        }
        void videoRef.current.play().catch(() => {});
      }
      // Start all in-range Track A1..An audio strips & B-Roll videos synchronously inside user gesture
      syncAllAuxiliaryMedia(startPlayhead, true, true);
    }
  }, [
    clips,
    audioTracks.length,
    isPlaying,
    activeClip,
    timelinePlayhead,
    projectTotalSecs,
    syncAllAuxiliaryMedia,
  ]);

  const handleVideoTimeUpdate = () => {
    const v = videoRef.current;
    if (!v || !activeClip || activeClip.kind !== "video") return;
    if (scrubbingRef.current) return;
    const pending = pendingSeekRef.current;
    if (pending && pending.clipId === activeClip.id && performance.now() < pending.expiresAt) {
      if (Math.abs(v.currentTime - pending.mediaTime) > 0.12) return;
      pendingSeekRef.current = null;
    }
    const startT = activeClip.inSecs || 0;
    const endT =
      activeClip.outSecs > startT + 0.05
        ? activeClip.outSecs
        : activeClip.sourceDurationSecs || v.duration || 0;
    setClipLocalTime(
      Math.max(0, (v.currentTime - startT) / Math.max(0.25, activeClip.speed || 1))
    );
    if (isPlaying && endT > 0 && v.currentTime >= endT - 0.04) {
      if (activeClipIdx + 1 < clips.length) {
        pendingSeekRef.current = null;
        triggerTransitionPreview(activeClipIdx);
        setActiveClipIdx((idx) => idx + 1);
        setClipLocalTime(0);
      } else if (previewLoop) {
        pendingSeekRef.current = null;
        setActiveClipIdx(0);
        setClipLocalTime(0);
        if (clips[0]?.kind === "video") {
          v.currentTime = clips[0].inSecs || 0;
          void v.play().catch(() => {});
        }
        syncAllAuxiliaryMedia(0, true, true);
      } else {
        v.pause();
        syncAllAuxiliaryMedia(projectTotalSecs, false, false);
        setIsPlaying(false);
      }
    }
  };

  // Zero-dialog inline Detach Audio (creates green waveform track directly underneath clip)
  const handleDetachAudioInline = useCallback(
    async (clip: TimelineClip) => {
      if (clip.kind !== "video") return;
      pushHistory();
      setBusyMsg(`Detaching audio from ${clip.fileName ?? "clip"}...`);
      setError(null);
      try {
        const res = await invoke<DetachedAudioResult>("detach_clip_audio_inline", {
          videoPath: clip.path,
        });
        const clipIdx = clips.findIndex((c) => c.id === clip.id);
        const startAt = clipIdx >= 0 ? layout.items[clipIdx]?.startSecs ?? 0 : 0;
        const track: TimelineAudioTrack = {
          id: makeId("aud"),
          path: res.path,
          label: `Audio: ${clip.fileName ?? "Clip"}`,
          startAtSecs: Number(startAt.toFixed(2)),
          trimInSecs: clip.inSecs,
          trimOutSecs:
            clip.outSecs > clip.inSecs + 0.05
              ? Math.min(clip.outSecs, res.durationSecs)
              : res.durationSecs,
          sourceDurationSecs: res.durationSecs,
          volume: clip.volume,
          fadeInSecs: 0,
          fadeOutSecs: 0,
          peaks: res.peaks,
          linkedClipId: clip.id,
          laneIndex: 0,
        };
        setClips((prev) =>
          prev.map((c) => (c.id === clip.id ? { ...c, muted: true } : c))
        );
        setAudioTracks((prev) => [...prev, track]);
        setSelection({ type: "audio", id: track.id });
        setNotice("Audio detached onto Track A1! Drag edges to trim or drag bar to slide.");
      } catch (err) {
        setError(`Detach audio failed: ${String(err)}`);
      } finally {
        setBusyMsg(null);
      }
    },
    [clips, layout.items, pushHistory]
  );

  // Extract audio from ALL unmuted video clips on V1 directly onto the Audio Line
  const handleExtractAllVideoAudios = useCallback(async () => {
    const targets = clips.filter((c) => c.kind === "video" && !c.muted);
    if (targets.length === 0) {
      setNotice("All video clips are already muted or extracted.");
      return;
    }
    pushHistory();
    setBusyMsg(`Extracting audio from ${targets.length} video clip(s)...`);
    setError(null);
    const created: TimelineAudioTrack[] = [];
    const mutedIds = new Set<string>();
    try {
      for (const clip of targets) {
        try {
          const res = await invoke<DetachedAudioResult>("detach_clip_audio_inline", {
            videoPath: clip.path,
          });
          const clipIdx = clips.findIndex((c) => c.id === clip.id);
          const startAt = clipIdx >= 0 ? layout.items[clipIdx]?.startSecs ?? 0 : 0;
          created.push({
            id: makeId("aud"),
            path: res.path,
            label: `Audio: ${clip.fileName ?? "Clip"}`,
            startAtSecs: Number(startAt.toFixed(2)),
            trimInSecs: clip.inSecs,
            trimOutSecs:
              clip.outSecs > clip.inSecs + 0.05
                ? Math.min(clip.outSecs, res.durationSecs)
                : res.durationSecs,
            sourceDurationSecs: res.durationSecs,
            volume: clip.volume,
            fadeInSecs: 0,
            fadeOutSecs: 0,
            muted: false,
            eqBands: [0, 0, 0, 0, 0],
            peaks: res.peaks,
            linkedClipId: clip.id,
            laneIndex: 0,
          });
          mutedIds.add(clip.id);
        } catch {
          // Skip silent video clips cleanly
        }
      }
      if (created.length > 0) {
        setClips((prev) =>
          prev.map((c) => (mutedIds.has(c.id) ? { ...c, muted: true } : c))
        );
        setAudioTracks((prev) => [...prev, ...created]);
        setSelection({ type: "audio", id: created[0].id });
        setNotice(`Extracted ${created.length} audio track(s) onto the Audio Line.`);
      } else {
        setNotice("No audio streams found in the unmuted video clips.");
      }
    } finally {
      setBusyMsg(null);
    }
  }, [clips, layout.items, pushHistory]);

  // Combine selected audio strips (or all unmuted audio strips) into one unified strip on Track A1
  const handleCombineAudioTracks = useCallback(
    async (onlySelected: boolean) => {
      const pool =
        onlySelected && selectedAudioIds.length >= 2
          ? audioTracks.filter((a) => selectedAudioIds.includes(a.id) && !a.muted)
          : audioTracks.filter((a) => !a.muted);
      if (pool.length < 2) {
        setNotice("Add or select at least 2 unmuted audio strips on the Audio Line to combine.");
        return;
      }
      pushHistory();
      setBusyMsg(`Combining ${pool.length} audio tracks into one unified strip...`);
      setError(null);
      try {
        const res = await invoke<DetachedAudioResult>("combine_audio_tracks_inline", {
          tracks: pool,
        });
        const minStart = Math.min(...pool.map((t) => Math.max(0, t.startAtSecs)));
        const mergedIds = new Set(pool.map((t) => t.id));
        const combined: TimelineAudioTrack = {
          id: makeId("aud"),
          path: res.path,
          label: `Combined Audio (${pool.length} tracks)`,
          startAtSecs: Number(minStart.toFixed(2)),
          trimInSecs: 0,
          trimOutSecs: res.durationSecs,
          sourceDurationSecs: res.durationSecs,
          volume: 1,
          fadeInSecs: 0,
          fadeOutSecs: 0,
          muted: false,
          eqBands: [0, 0, 0, 0, 0],
          peaks: res.peaks,
        };
        setAudioTracks((prev) => [
          ...prev.filter((a) => !mergedIds.has(a.id)),
          combined,
        ]);
        setSelectedAudioIds([combined.id]);
        setSelection({ type: "audio", id: combined.id });
        setNotice(
          `Combined ${pool.length} audio tracks into 1 unified strip (${res.durationSecs.toFixed(1)}s)`
        );
      } catch (err) {
        setError(`Combine audio failed: ${String(err)}`);
      } finally {
        setBusyMsg(null);
      }
    },
    [audioTracks, selectedAudioIds, pushHistory]
  );

  // Split any video clip OR audio strip at an exact timeline timestamp (cursor or playhead)
  const splitAtTimelineTime = useCallback(
    (atTimeSecs: number, targetOverride?: Selection) => {
      const target = targetOverride ?? selection;
      if (target?.type === "audio") {
        const at = audioTracks.find((a) => a.id === target.id);
        if (!at) return;
        const offsetInAudio = atTimeSecs - at.startAtSecs;
        const clipLen = effectiveAudioDuration(at);
        if (offsetInAudio <= 0.15 || offsetInAudio >= clipLen - 0.15) {
          setNotice("Move the cursor inside the audio strip to split it.");
          return;
        }
        pushHistory();
        const splitMedia = Number((at.trimInSecs + offsetInAudio).toFixed(2));
        const first: TimelineAudioTrack = { ...at, trimOutSecs: splitMedia };
        const second: TimelineAudioTrack = {
          ...at,
          id: makeId("aud"),
          startAtSecs: Number(atTimeSecs.toFixed(2)),
          trimInSecs: splitMedia,
        };
        setAudioTracks((prev) =>
          prev.flatMap((a) => (a.id === at.id ? [first, second] : [a]))
        );
        setSelection({ type: "audio", id: second.id });
        setNotice(`Split audio track at ${formatTimecode(atTimeSecs)}`);
        return;
      }

      const { clipIndex, localSecs } = locateTimelinePosition(layout.items, atTimeSecs);
      const targetIdx =
        target?.type === "clip"
          ? Math.max(0, clips.findIndex((c) => c.id === target.id))
          : clipIndex;
      const clip = clips[targetIdx];
      const clipItem = layout.items[targetIdx];
      if (!clip || !clipItem || clip.kind !== "video") {
        setNotice("Place the cursor over a video clip to split it.");
        return;
      }
      const local =
        target?.type === "clip"
          ? Math.max(0, Math.min(clipItem.durationSecs, atTimeSecs - clipItem.startSecs))
          : localSecs;
      const splitAt = computeMediaTimeForClip(clip, local);
      const endT =
        clip.outSecs > clip.inSecs + 0.1 ? clip.outSecs : clip.sourceDurationSecs || 5;
      if (splitAt <= clip.inSecs + 0.15 || splitAt >= endT - 0.15) {
        setNotice("Move the cursor inside the video clip to split it.");
        return;
      }
      pushHistory();
      const first: TimelineClip = { ...clip, outSecs: Number(splitAt.toFixed(2)) };
      const second: TimelineClip = {
        ...clip,
        id: makeId("clip"),
        inSecs: Number(splitAt.toFixed(2)),
        outSecs: endT,
      };
      setClips((prev) => {
        const next = [...prev];
        next.splice(targetIdx, 1, first, second);
        return next;
      });
      setTransitions((prev) => {
        const next = [...prev];
        next.splice(targetIdx, 0, { kind: "none", durationSecs: 0.5 });
        return next;
      });
      setActiveClipIdx(targetIdx + 1);
      setClipLocalTime(0);
      setSelection({ type: "clip", id: second.id });
      setNotice(`Split video clip at ${formatTimecode(atTimeSecs)}`);
    },
    [selection, audioTracks, layout.items, clips, pushHistory]
  );

  const handleSplitAtPlayhead = useCallback(() => {
    splitAtTimelineTime(timelinePlayhead);
  }, [splitAtTimelineTime, timelinePlayhead]);

  // Trim Start or End edge of a video clip, audio strip, V2 overlay, or T1 title to an exact timeline time
  const trimTargetEdgeAtTime = useCallback(
    (atTimeSecs: number, edge: "start" | "end", targetOverride?: Selection) => {
      const target = targetOverride ?? selection;
      if (target?.type === "audio") {
        const at = audioTracks.find((a) => a.id === target.id);
        if (!at) return;
        const dur = effectiveAudioDuration(at);
        const offset = atTimeSecs - at.startAtSecs;
        if (edge === "start") {
          if (offset <= 0.05 || offset >= dur - 0.2) {
            setNotice("Cursor must be inside the audio strip to trim its start.");
            return;
          }
          pushHistory();
          setAudioTracks((prev) =>
            prev.map((a) =>
              a.id === at.id
                ? {
                    ...a,
                    startAtSecs: Number(atTimeSecs.toFixed(2)),
                    trimInSecs: Number((a.trimInSecs + offset).toFixed(2)),
                  }
                : a
            )
          );
          setNotice(`Trimmed audio start to ${formatTimecode(atTimeSecs)}`);
        } else {
          if (offset <= 0.2 || offset >= dur - 0.05) {
            setNotice("Cursor must be inside the audio strip to trim its end.");
            return;
          }
          pushHistory();
          setAudioTracks((prev) =>
            prev.map((a) =>
              a.id === at.id
                ? { ...a, trimOutSecs: Number((a.trimInSecs + offset).toFixed(2)) }
                : a
            )
          );
          setNotice(`Trimmed audio end to ${formatTimecode(atTimeSecs)}`);
        }
        return;
      }

      if (target?.type === "overlay") {
        const ov = overlays.find((o) => o.id === target.id);
        if (!ov) return;
        pushHistory();
        if (edge === "start" && atTimeSecs < ov.endSecs - 0.3) {
          setOverlays((prev) =>
            prev.map((o) =>
              o.id === ov.id ? { ...o, startSecs: Number(atTimeSecs.toFixed(2)) } : o
            )
          );
        } else if (edge === "end" && atTimeSecs > ov.startSecs + 0.3) {
          setOverlays((prev) =>
            prev.map((o) =>
              o.id === ov.id ? { ...o, endSecs: Number(atTimeSecs.toFixed(2)) } : o
            )
          );
        }
        return;
      }

      if (target?.type === "media_overlay") {
        const mo = mediaOverlays.find((m) => m.id === target.id);
        if (!mo) return;
        pushHistory();
        if (edge === "start" && atTimeSecs < mo.endSecs - 0.3) {
          setMediaOverlays((prev) =>
            prev.map((m) =>
              m.id === mo.id ? { ...m, startSecs: Number(atTimeSecs.toFixed(2)) } : m
            )
          );
        } else if (edge === "end" && atTimeSecs > mo.startSecs + 0.3) {
          setMediaOverlays((prev) =>
            prev.map((m) =>
              m.id === mo.id ? { ...m, endSecs: Number(atTimeSecs.toFixed(2)) } : m
            )
          );
        }
        return;
      }

      const { clipIndex } = locateTimelinePosition(layout.items, atTimeSecs);
      const targetIdx =
        target?.type === "clip"
          ? Math.max(0, clips.findIndex((c) => c.id === target.id))
          : clipIndex;
      const clip = clips[targetIdx];
      const clipItem = layout.items[targetIdx];
      if (!clip || !clipItem) return;
      const local = Math.max(0, Math.min(clipItem.durationSecs, atTimeSecs - clipItem.startSecs));
      const patch = trimClipRangeAtLocalTime(clip, local, edge);
      if (!patch) {
        setNotice("Move cursor inside the clip to trim.");
        return;
      }
      pushHistory();
      setClips((prev) => prev.map((c) => (c.id === clip.id ? { ...c, ...patch } : c)));
      setNotice(
        `Trimmed clip ${edge === "start" ? "start" : "end"} to ${formatTimecode(atTimeSecs)}`
      );
    },
    [selection, audioTracks, overlays, mediaOverlays, layout.items, clips, pushHistory]
  );

  const clientXToTimelineTime = useCallback(
    (clientX: number) => {
      if (!rulerRef.current) return timelinePlayhead;
      const rect = rulerRef.current.getBoundingClientRect();
      return Math.max(0, pxToTime(Math.max(0, clientX - rect.left), pxPerSec));
    },
    [pxPerSec, timelinePlayhead]
  );

  const openTimelineContextMenu = useCallback(
    (e: React.MouseEvent, target: Selection) => {
      e.preventDefault();
      e.stopPropagation();
      const t = clientXToTimelineTime(e.clientX);
      setSelection(target);
      seekToTimelineTime(t);
      const menuW = 230;
      const menuH = 290;
      const x = Math.min(e.clientX, window.innerWidth - menuW - 12);
      const y = Math.min(e.clientY, window.innerHeight - menuH - 12);
      setContextMenu({ x: Math.max(8, x), y: Math.max(8, y), timeSecs: t, target });
    },
    [clientXToTimelineTime, seekToTimelineTime]
  );

  // Close context menu on any outside click or Escape
  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setContextMenu(null);
    };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [contextMenu]);

  // Freeze Frame at Playhead (captures exact PNG still & inserts 2.5s hold clip)
  const handleFreezeFrameAtPlayhead = useCallback(async () => {
    if (!activeClip || activeClip.kind !== "video") {
      setNotice("Select a video clip to insert a Freeze Frame.");
      return;
    }
    const mediaTime =
      (activeClip.inSecs || 0) + clipLocalTime * Math.max(0.25, activeClip.speed || 1);
    setBusyMsg("Capturing freeze frame...");
    setError(null);
    try {
      const pngPath = await invoke<string>("capture_freeze_frame_inline", {
        videoPath: activeClip.path,
        timeSecs: mediaTime,
      });
      pushHistory();
      const freezeClip: TimelineClip = {
        id: makeId("freeze"),
        kind: "image",
        path: pngPath,
        fileName: `Freeze (${formatTimecode(timelinePlayhead)})`,
        inSecs: 0,
        outSecs: 2.5,
        durationSecs: 2.5,
        speed: 1,
        volume: 1,
        muted: true,
        crop: activeClip.crop ?? null,
        rotate: activeClip.rotate,
        flipH: activeClip.flipH,
        flipV: activeClip.flipV,
        colorFilter: activeClip.colorFilter,
        brightness: activeClip.brightness,
        contrast: activeClip.contrast,
        saturation: activeClip.saturation,
        vignette: activeClip.vignette,
        kenBurns: "none",
        filmstripUrl: convertFileSrc(pngPath),
      };
      setClips((prev) => {
        const next = [...prev];
        next.splice(activeClipIdx + 1, 0, freezeClip);
        return next;
      });
      setTransitions((prev) => {
        const next = [...prev];
        next.splice(activeClipIdx, 0, { kind: "none", durationSecs: 0.5 });
        return next;
      });
      setActiveClipIdx(activeClipIdx + 1);
      setClipLocalTime(0);
      setSelection({ type: "clip", id: freezeClip.id });
      setNotice(`Inserted 2.5s Freeze Frame at ${formatTimecode(timelinePlayhead)}`);
    } catch (err) {
      setError(`Freeze frame failed: ${String(err)}`);
    } finally {
      setBusyMsg(null);
    }
  }, [activeClip, activeClipIdx, clipLocalTime, pushHistory, timelinePlayhead]);

  // Duplicate active or selected clip on Track V1
  const handleDuplicateSelectedClip = useCallback(() => {
    const targetIdx =
      selection?.type === "clip"
        ? clips.findIndex((c) => c.id === selection.id)
        : activeClipIdx;
    const src = clips[targetIdx];
    if (!src) return;
    pushHistory();
    const cloned: TimelineClip = {
      ...src,
      id: makeId("clip"),
      fileName: src.fileName ? `${src.fileName} (Copy)` : "Clip (Copy)",
    };
    setClips((prev) => {
      const next = [...prev];
      next.splice(targetIdx + 1, 0, cloned);
      return next;
    });
    setTransitions((prev) => {
      const next = [...prev];
      next.splice(targetIdx, 0, { kind: "dissolve", durationSecs: 0.75 });
      return next;
    });
    setActiveClipIdx(targetIdx + 1);
    setSelection({ type: "clip", id: cloned.id });
    setNotice("Duplicated clip on Track V1");
  }, [selection, clips, activeClipIdx, pushHistory]);

  // Add B-Roll video, PiP, or Logo image onto Track V2
  const handleAddMediaOverlay = async () => {
    const picked = await open({
      title: "Add B-Roll Video, PiP, or Logo Overlay (Track V2)",
      multiple: true,
      filters: [
        {
          name: "Images & Videos",
          extensions: ["png", "webp", "jpg", "jpeg", "mp4", "mov", "mkv", "webm"],
        },
      ],
    });
    if (!picked) return;
    pushHistory();
    const paths = Array.isArray(picked) ? picked : [picked];
    const metas = await invoke<FileMetadata[]>("inspect_paths", { paths });
    const created: TimelineMediaOverlay[] = metas
      .filter((m) => m.mediaKind === "image" || m.mediaKind === "video")
      .map((m) => ({
        id: makeId("v2"),
        kind: m.mediaKind === "video" ? "video" : "image",
        path: m.path,
        fileName: m.fileName,
        startSecs: Number(timelinePlayhead.toFixed(2)),
        endSecs: Number(
          (timelinePlayhead + Math.min(8, m.durationSecs ?? 4)).toFixed(2)
        ),
        x: 0.66,
        y: 0.06,
        scalePercent: 28,
        opacity: 1,
        muted: true,
      }));
    if (created.length === 0) return;
    setMediaOverlays((prev) => [...prev, ...created]);
    setSelection({ type: "media_overlay", id: created[0].id });
    setNotice(`Added ${created.length} overlay(s) to Track V2! Drag to position or trim.`);
  };

  // Add styled Title / Caption onto Track T1 and open Title Inspector immediately
  const handleAddStyledTitle = () => {
    pushHistory();
    const ov: TimelineOverlay = {
      id: makeId("ov"),
      text: "Your Title Here",
      startSecs: Number(timelinePlayhead.toFixed(2)),
      endSecs: Number((timelinePlayhead + 3.5).toFixed(2)),
      position: "bottom",
      fontSize: 36,
      colorHex: "#ffffff",
      bgHex: "#0f172a",
      opacity: 0.92,
    };
    setOverlays((prev) => [...prev, ov]);
    setSelection({ type: "overlay", id: ov.id });
    setNotice("Added styled title on Track T1! Customize style in the Inspector.");
  };

  // Instant snapshot of current video frame as PNG download
  const handleSaveCurrentFrame = async () => {
    if (!activeClip || activeClip.kind === "title_card") return;
    if (activeClip.kind === "video") {
      const mediaTime =
        (activeClip.inSecs || 0) + clipLocalTime * Math.max(0.25, activeClip.speed || 1);
      setBusyMsg("Saving current frame...");
      try {
        const pngPath = await invoke<string>("capture_freeze_frame_inline", {
          videoPath: activeClip.path,
          timeSecs: mediaTime,
        });
        setNotice(`Saved frame PNG -> ${pngPath.split(/[\\/]/).pop()}`);
        await revealItemInDir(pngPath);
      } catch (err) {
        setError(`Snapshot failed: ${String(err)}`);
      } finally {
        setBusyMsg(null);
      }
    } else {
      await revealItemInDir(activeClip.path);
    }
  };

  // Keyboard shortcuts inside Editor
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) handleRedo();
        else handleUndo();
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "d") {
        e.preventDefault();
        if (selection?.type === "audio") {
          const src = audioTracks.find((a) => a.id === selection.id);
          if (src) {
            pushHistory();
            const dur = effectiveAudioDuration(src);
            const dup: TimelineAudioTrack = {
              ...src,
              id: makeId("aud"),
              label: `${src.label} (Copy)`,
              startAtSecs: Number((src.startAtSecs + dur).toFixed(2)),
              linkedClipId: undefined,
            };
            setAudioTracks((prev) => [...prev, dup]);
            setSelection({ type: "audio", id: dup.id });
            setNotice("Duplicated audio strip on the same lane");
          }
        } else {
          handleDuplicateSelectedClip();
        }
        return;
      }
      if (e.key === "?") {
        e.preventDefault();
        setShowShortcutsHelp((s) => !s);
        return;
      }
      if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        setPxPerSec((p) => Math.min(220, p + 10));
        return;
      }
      if (e.key === "-" || e.key === "_") {
        e.preventDefault();
        setPxPerSec((p) => Math.max(12, p - 10));
        return;
      }
      if (e.key === "m" || e.key === "M") {
        e.preventDefault();
        if (selection?.type === "audio") {
          setAudioTracks((prev) =>
            prev.map((a) => (a.id === selection.id ? { ...a, muted: !a.muted } : a))
          );
        } else if (activeClip) {
          setClips((prev) =>
            prev.map((c) => (c.id === activeClip.id ? { ...c, muted: !c.muted } : c))
          );
        }
        return;
      }
      if (e.altKey && selection?.type === "audio") {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          e.preventDefault();
          const delta = (e.key === "ArrowRight" ? 1 : -1) * (e.shiftKey ? 1 : 0.1);
          setAudioTracks((prev) =>
            prev.map((a) =>
              a.id === selection.id
                ? { ...a, startAtSecs: Number(Math.max(0, a.startAtSecs + delta).toFixed(2)) }
                : a
            )
          );
          return;
        }
        if (e.key === "ArrowUp" || e.key === "ArrowDown") {
          e.preventDefault();
          const delta = e.key === "ArrowDown" ? 1 : -1;
          setAudioTracks((prev) =>
            prev.map((a) => {
              if (a.id !== selection.id) return a;
              const cur = resolveAudioTrackLane(a);
              const next = Math.max(0, Math.min(explicitAudioLaneCount - 1, cur + delta));
              return { ...a, laneIndex: next };
            })
          );
          return;
        }
      }
      if (e.key === " ") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === "s" || e.key === "S") {
        e.preventDefault();
        handleSplitAtPlayhead();
      } else if (e.key === "f" || e.key === "F") {
        e.preventDefault();
        void handleFreezeFrameAtPlayhead();
      } else if ((e.key === "d" || e.key === "D") && activeClip?.kind === "video") {
        e.preventDefault();
        void handleDetachAudioInline(activeClip);
      } else if (e.key === "c" || e.key === "C") {
        e.preventDefault();
        setCropMode((m) => (m === "off" ? "fill" : "off"));
      } else if (e.key === "[" || e.key === "i" || e.key === "I") {
        e.preventDefault();
        trimTargetEdgeAtTime(timelinePlayhead, "start");
      } else if (e.key === "]" || e.key === "o" || e.key === "O") {
        e.preventDefault();
        trimTargetEdgeAtTime(timelinePlayhead, "end");
      } else if (e.key === "j" || e.key === "J") {
        e.preventDefault();
        seekToTimelineTime(timelinePlayhead - 1);
      } else if (e.key === "k" || e.key === "K") {
        e.preventDefault();
        if (isPlaying) togglePlay();
      } else if (e.key === "l" || e.key === "L") {
        e.preventDefault();
        seekToTimelineTime(timelinePlayhead + 1);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        seekToTimelineTime(timelinePlayhead - (e.shiftKey ? 1 : 0.1));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        seekToTimelineTime(timelinePlayhead + (e.shiftKey ? 1 : 0.1));
      } else if (e.key === "Delete" || e.key === "Backspace") {
        if (!selection) return;
        e.preventDefault();
        if (selection.type === "clip") {
          const idx = clips.findIndex((c) => c.id === selection.id);
          if (idx >= 0) {
            pushHistory();
            setClips((prev) => prev.filter((_, i) => i !== idx));
            setTransitions((prev) => {
              const next = [...prev];
              if (idx < next.length) next.splice(idx, 1);
              else if (next.length > 0) next.pop();
              return next;
            });
            setActiveClipIdx((cur) => Math.max(0, Math.min(cur, clips.length - 2)));
            setSelection(null);
          }
        } else if (selection.type === "audio") {
          const at = audioTracks.find((a) => a.id === selection.id);
          pushHistory();
          if (at?.linkedClipId) {
            setClips((prev) =>
              prev.map((c) => (c.id === at.linkedClipId ? { ...c, muted: false } : c))
            );
          }
          setAudioTracks((prev) => prev.filter((a) => a.id !== selection.id));
          setSelection(null);
        } else if (selection.type === "overlay") {
          pushHistory();
          setOverlays((prev) => prev.filter((o) => o.id !== selection.id));
          setSelection(null);
        } else if (selection.type === "media_overlay") {
          pushHistory();
          setMediaOverlays((prev) => prev.filter((m) => m.id !== selection.id));
          setSelection(null);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    handleUndo,
    handleRedo,
    handleDuplicateSelectedClip,
    handleFreezeFrameAtPlayhead,
    togglePlay,
    handleSplitAtPlayhead,
    trimTargetEdgeAtTime,
    isPlaying,
    handleDetachAudioInline,
    activeClip,
    seekToTimelineTime,
    timelinePlayhead,
    selection,
    clips,
    audioTracks,
    explicitAudioLaneCount,
    pushHistory,
  ]);

  // Import Videos, Photos & Audio directly into the Middle Media Bin Grid
  const handleImportToMediaBin = async () => {
    const picked = await open({
      title: "Import Videos, Photos & Audio to Media Grid",
      multiple: true,
      filters: [
        {
          name: "All Media (Video, Photo, Audio)",
          extensions: [
            "mp4",
            "mov",
            "mkv",
            "webm",
            "m4v",
            "avi",
            "jpg",
            "jpeg",
            "png",
            "webp",
            "mp3",
            "m4a",
            "wav",
            "flac",
            "ogg",
            "aac",
          ],
        },
      ],
    });
    if (!picked) return;
    const paths = Array.isArray(picked) ? picked : [picked];
    setBusyMsg(`Importing ${paths.length} item(s) to Media Grid...`);
    try {
      const metas = await invoke<FileMetadata[]>("inspect_paths", { paths });
      setMediaBin((prev) => {
        const existing = new Set(prev.map((a) => a.path));
        const added: MediaBinAsset[] = metas
          .filter(
            (m) =>
              (m.mediaKind === "video" || m.mediaKind === "image" || m.mediaKind === "audio") &&
              !existing.has(m.path)
          )
          .map((m) => ({
            id: makeId("bin"),
            kind: m.mediaKind === "image" ? "image" : m.mediaKind === "audio" ? "audio" : "video",
            path: m.path,
            fileName: m.fileName,
            durationSecs: m.durationSecs ?? undefined,
            sizeBytes: m.sizeBytes,
            thumbnailDataUrl: m.thumbnailDataUrl,
          }));
        return [...prev, ...added];
      });
      setNotice(`Imported ${metas.length} item(s) into Media Grid. Click + or drag onto timeline!`);
    } catch (err) {
      setError(`Import failed: ${String(err)}`);
    } finally {
      setBusyMsg(null);
    }
  };

  // Add a Media Bin Grid asset directly onto Track V1, Track V2, or a specific Audio Lane (0, 1, 2...)
  const addBinAssetToTimeline = useCallback(
    async (
      asset: MediaBinAsset,
      target: "v1" | "v2" | number,
      atTimeSecs?: number
    ) => {
      pushHistory();
      const startAt = Number(Math.max(0, atTimeSecs ?? timelinePlayhead).toFixed(2));
      if (asset.kind === "audio" || typeof target === "number") {
        const lane = typeof target === "number" ? target : 1;
        const dur = asset.durationSecs ?? 15;
        const track: TimelineAudioTrack = {
          id: makeId("aud"),
          path: asset.path,
          label: asset.fileName,
          startAtSecs: startAt,
          trimInSecs: 0,
          trimOutSecs: dur,
          sourceDurationSecs: dur,
          volume: 0.9,
          fadeInSecs: 0.3,
          fadeOutSecs: 0.5,
          muted: false,
          eqBands: [0, 0, 0, 0, 0],
          laneIndex: lane,
        };
        setAudioTracks((prev) => [...prev, track]);
        setSelection({ type: "audio", id: track.id });
        setNotice(`Added "${asset.fileName}" to Audio Line A${lane + 1}`);
        invoke<number[]>("extract_audio_peaks", { mediaPath: track.path, bins: 80 })
          .then((peaks) => {
            setAudioTracks((prev) =>
              prev.map((a) => (a.id === track.id ? { ...a, peaks } : a))
            );
          })
          .catch(() => {});
        return;
      }
      if (target === "v2") {
        const dur = Math.min(8, asset.durationSecs ?? 4);
        const mo: TimelineMediaOverlay = {
          id: makeId("v2"),
          kind: asset.kind === "video" ? "video" : "image",
          path: asset.path,
          fileName: asset.fileName,
          startSecs: startAt,
          endSecs: Number((startAt + dur).toFixed(2)),
          x: 0.66,
          y: 0.06,
          scalePercent: 28,
          opacity: 1,
          muted: true,
        };
        setMediaOverlays((prev) => [...prev, mo]);
        setSelection({ type: "media_overlay", id: mo.id });
        setNotice(`Added "${asset.fileName}" to Overlay Track V2`);
        return;
      }
      await addMediaFiles([asset.path]);
    },
    [pushHistory, timelinePlayhead, addMediaFiles]
  );

  // Align an audio strip to the active V1 video clip's start (and optionally match its exact duration)
  const syncAudioToActiveVideo = useCallback(
    (audioId: string, matchDuration: boolean) => {
      const clipLayout = layout.items[activeClipIdx];
      if (!clipLayout) {
        setNotice("Add a video clip on V1 first to match audio to it.");
        return;
      }
      pushHistory();
      setAudioTracks((prev) =>
        prev.map((a) => {
          if (a.id !== audioId) return a;
          const nextStart = Number(clipLayout.startSecs.toFixed(2));
          if (!matchDuration) {
            return { ...a, startAtSecs: nextStart };
          }
          const srcDur = a.sourceDurationSecs ?? 60;
          const nextOut = Number(
            Math.min(srcDur, a.trimInSecs + clipLayout.durationSecs).toFixed(2)
          );
          return { ...a, startAtSecs: nextStart, trimOutSecs: nextOut };
        })
      );
      setNotice(
        matchDuration
          ? `Aligned & trimmed audio to match Clip #${activeClipIdx + 1} (${clipLayout.durationSecs.toFixed(1)}s)`
          : `Aligned audio start to Clip #${activeClipIdx + 1} (${formatTimecode(clipLayout.startSecs)})`
      );
    },
    [layout.items, activeClipIdx, pushHistory]
  );

  const filteredMediaBin = useMemo(() => {
    const q = mediaBinSearch.trim().toLowerCase();
    return mediaBin.filter((item) => {
      if (mediaBinFilter !== "all" && item.kind !== mediaBinFilter) return false;
      if (q && !item.fileName.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [mediaBin, mediaBinFilter, mediaBinSearch]);

  const handleAddVideosOrPhotos = async () => {
    const picked = await open({
      title: "Add Videos or Photos to Timeline",
      multiple: true,
      filters: [
        {
          name: "Videos & Photos",
          extensions: ["mp4", "mov", "mkv", "webm", "m4v", "avi", "jpg", "jpeg", "png", "webp"],
        },
      ],
    });
    if (!picked) return;
    pushHistory();
    await addMediaFiles(Array.isArray(picked) ? picked : [picked]);
  };

  const handleAddTitleCard = () => {
    pushHistory();
    const tc: TimelineClip = {
      id: makeId("title"),
      kind: "title_card",
      path: "",
      fileName: "Title Card",
      inSecs: 0,
      outSecs: 3.5,
      durationSecs: 3.5,
      speed: 1,
      volume: 1,
      muted: true,
      crop: null,
      rotate: 0,
      flipH: false,
      flipV: false,
      colorFilter: "none",
      brightness: 0,
      contrast: 1,
      saturation: 1,
      vignette: false,
      kenBurns: "none",
      titleText: "Chapter Title",
      subtitleText: "Made with Wandel Studio",
      bgHex: "#0f172a",
      accentHex: "#6366f1",
    };
    setClips((prev) => {
      const merged = [...prev, tc];
      if (merged.length > 1) {
        setTransitions((pt) => [...pt, { kind: "dissolve", durationSecs: 0.75 }]);
      }
      return merged;
    });
    setSelection({ type: "clip", id: tc.id });
    setActiveClipIdx(clips.length);
  };

  const handleAddAudioFile = async () => {
    const picked = await open({
      title: "Add Music or Voiceover to Audio Track A1",
      multiple: true,
      filters: [{ name: "Audio", extensions: ["mp3", "m4a", "wav", "flac", "ogg", "aac"] }],
    });
    if (!picked) return;
    pushHistory();
    const paths = Array.isArray(picked) ? picked : [picked];
    const metas = await invoke<FileMetadata[]>("inspect_paths", { paths });
    setMediaBin((prev) => {
      const existing = new Set(prev.map((a) => a.path));
      const added: MediaBinAsset[] = metas
        .filter((m) => !existing.has(m.path))
        .map((m) => ({
          id: makeId("bin"),
          kind: "audio",
          path: m.path,
          fileName: m.fileName,
          durationSecs: m.durationSecs ?? 30,
          sizeBytes: m.sizeBytes,
          thumbnailDataUrl: null,
        }));
      return [...prev, ...added];
    });
    const newTracks: TimelineAudioTrack[] = metas.map((m) => ({
      id: makeId("aud"),
      path: m.path,
      label: m.fileName,
      startAtSecs: Number(timelinePlayhead.toFixed(2)),
      trimInSecs: 0,
      trimOutSecs: m.durationSecs ?? 0,
      sourceDurationSecs: m.durationSecs ?? 30,
      volume: 0.85,
      fadeInSecs: 0.5,
      fadeOutSecs: 1.0,
      muted: false,
      eqBands: [0, 0, 0, 0, 0],
      laneIndex: 1,
    }));
    setAudioTracks((prev) => [...prev, ...newTracks]);
    if (newTracks[0]) setSelection({ type: "audio", id: newTracks[0].id });

    // Extract real waveform peaks in background
    for (const nt of newTracks) {
      invoke<number[]>("extract_audio_peaks", { mediaPath: nt.path, bins: 80 })
        .then((peaks) => {
          setAudioTracks((prev) =>
            prev.map((a) => (a.id === nt.id ? { ...a, peaks } : a))
          );
        })
        .catch(() => {});
    }
  };

  const handleSaveProject = async () => {
    const dest = await save({
      title: "Save Wandel Video Project",
      defaultPath: "my_movie.wandelproj.json",
      filters: [{ name: "Wandel Project", extensions: ["json"] }],
    });
    if (!dest) return;
    try {
      const project: TimelineProject = {
        width,
        height,
        fps,
        codec,
        quality,
        useHardwareAccel,
        clips,
        transitions,
        audioTracks,
        overlays,
        mediaOverlays,
        branding,
      };
      await invoke<number>("save_timeline_project_file", { path: dest, project });
      setNotice(`Saved project -> ${dest.split(/[\\/]/).pop()}`);
    } catch (err) {
      setError(`Save project failed: ${String(err)}`);
    }
  };

  const handleLoadProject = async () => {
    const picked = await open({
      title: "Open Wandel Video Project",
      multiple: false,
      filters: [{ name: "Wandel Project", extensions: ["json"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const proj = await invoke<TimelineProject>("load_timeline_project_file", {
        path: picked,
      });
      pushHistory();
      setWidth(proj.width);
      setHeight(proj.height);
      setFps(proj.fps);
      setCodec(proj.codec);
      setQuality(proj.quality);
      setUseHardwareAccel(proj.useHardwareAccel);
      setClips(proj.clips);
      setTransitions(proj.transitions);
      setAudioTracks(proj.audioTracks);
      setOverlays(proj.overlays);
      setMediaOverlays(proj.mediaOverlays ?? []);
      if (proj.branding) setBranding(proj.branding);
      setActiveClipIdx(0);
      setClipLocalTime(0);
      // Hydrate Media Grid automatically from loaded project assets
      const assetPaths = Array.from(
        new Set([
          ...proj.clips.filter((c) => c.path).map((c) => c.path),
          ...proj.audioTracks.filter((a) => a.path).map((a) => a.path),
          ...(proj.mediaOverlays ?? []).filter((m) => m.path).map((m) => m.path),
        ])
      );
      if (assetPaths.length > 0) {
        invoke<FileMetadata[]>("inspect_paths", { paths: assetPaths })
          .then((metas) => {
            setMediaBin(
              metas
                .filter(
                  (m) =>
                    m.mediaKind === "video" ||
                    m.mediaKind === "image" ||
                    m.mediaKind === "audio"
                )
                .map((m) => ({
                  id: makeId("bin"),
                  kind:
                    m.mediaKind === "image"
                      ? "image"
                      : m.mediaKind === "audio"
                      ? "audio"
                      : "video",
                  path: m.path,
                  fileName: m.fileName,
                  durationSecs: m.durationSecs ?? undefined,
                  sizeBytes: m.sizeBytes,
                  thumbnailDataUrl: m.thumbnailDataUrl,
                }))
            );
          })
          .catch(() => {});
      }
      setNotice(`Loaded project (${proj.clips.length} clips)`);
    } catch (err) {
      setError(`Load project failed: ${String(err)}`);
    }
  };

  const updateClip = (id: string, patch: Partial<TimelineClip>) => {
    setClips((prev) => prev.map((c) => (c.id === id ? { ...c, ...patch } : c)));
  };

  const removeClip = (idx: number) => {
    pushHistory();
    setClips((prev) => prev.filter((_, i) => i !== idx));
    setTransitions((prev) => {
      const next = [...prev];
      if (idx < next.length) next.splice(idx, 1);
      else if (next.length > 0) next.pop();
      return next;
    });
    setActiveClipIdx((cur) => Math.max(0, Math.min(cur, clips.length - 2)));
    setSelection(null);
  };

  const moveClip = (idx: number, dir: -1 | 1) => {
    const target = idx + dir;
    if (target < 0 || target >= clips.length) return;
    pushHistory();
    setClips((prev) => {
      const next = [...prev];
      const tmp = next[idx];
      next[idx] = next[target];
      next[target] = tmp;
      return next;
    });
    setActiveClipIdx(target);
  };

  const handleExport = async () => {
    if (clips.length === 0) return;
    const dest = await save({
      title: "Export Edited Video",
      defaultPath: "wandel_edited_video.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setExporting(true);
    setExportPercent(2);
    setExportStage("Starting GPU render...");
    setError(null);
    setNotice(null);

    // Honor Lane Mute (mutedAudioLanes) during export so muted lanes stay muted in final MP4
    const exportAudioTracks = audioTracks.map((at) => ({
      ...at,
      muted: Boolean(at.muted) || mutedAudioLanes.has(resolveAudioTrackLane(at)),
    }));
    const project: TimelineProject = {
      width,
      height,
      fps,
      codec,
      quality,
      useHardwareAccel,
      clips,
      transitions,
      audioTracks: exportAudioTracks,
      overlays,
      mediaOverlays,
      branding,
    };

    const channel = new Channel<TimelineProgressEvent>();
    channel.onmessage = (ev) => {
      setExportPercent(ev.percent);
      setExportStage(ev.stage);
    };

    try {
      const res = await invoke<TimelineRenderResult>("render_timeline_project", {
        project,
        outputPath: dest,
        onProgress: channel,
      });
      const msg = `Exported ${res.durationSecs.toFixed(1)}s video (${formatBytes(res.outputBytes)}, ${res.encoderUsed})`;
      setNotice(msg);
      onStatus?.(msg);
      await revealItemInDir(res.outputPath);
    } catch (err) {
      setError(`Export failed: ${String(err)}`);
    } finally {
      setExporting(false);
    }
  };

  const selectedClip =
    selection?.type === "clip" ? clips.find((c) => c.id === selection.id) ?? null : null;
  const selectedTransition =
    selection?.type === "transition" ? transitions[selection.index] ?? null : null;
  const selectedAudio =
    selection?.type === "audio"
      ? audioTracks.find((a) => a.id === selection.id) ?? null
      : null;
  const selectedOverlay =
    selection?.type === "overlay"
      ? overlays.find((o) => o.id === selection.id) ?? null
      : null;
  const selectedMediaOverlay =
    selection?.type === "media_overlay"
      ? mediaOverlays.find((m) => m.id === selection.id) ?? null
      : null;

  const updateOverlay = (id: string, patch: Partial<TimelineOverlay>) => {
    setOverlays((prev) => prev.map((o) => (o.id === id ? { ...o, ...patch } : o)));
  };
  const updateMediaOverlay = (id: string, patch: Partial<TimelineMediaOverlay>) => {
    setMediaOverlays((prev) => prev.map((m) => (m.id === id ? { ...m, ...patch } : m)));
  };

  const top10Transitions = useMemo(
    () => transitionCatalog.filter((t) => t.top10),
    [transitionCatalog]
  );

  const filteredTransitions = useMemo(() => {
    const q = transitionSearch.trim().toLowerCase();
    if (!q) return transitionCatalog;
    return transitionCatalog.filter(
      (t) =>
        t.label.toLowerCase().includes(q) ||
        t.id.toLowerCase().includes(q) ||
        t.category.toLowerCase().includes(q)
    );
  }, [transitionCatalog, transitionSearch]);

  const activePreviewCss = useMemo(() => {
    if (!activeClip) return "none";
    return buildVideoCssFilter({
      ...DEFAULT_SETTINGS.video,
      colorFilter: activeClip.colorFilter,
      brightness: activeClip.brightness,
      contrast: activeClip.contrast,
      saturation: activeClip.saturation,
    });
  }, [activeClip]);

  // Calibrated time ruler ticks (covers both Video Line V1 and Audio Line A1..An)
  const rulerTotalSecs = Math.max(12, Math.ceil(projectTotalSecs + 4));
  const timelineContentW = Math.max(760, Math.ceil(timeToPx(rulerTotalSecs, pxPerSec)));
  const { majorSecs, minorSecs } = chooseRulerStep(pxPerSec);
  const rulerTicks = useMemo(() => {
    const ticks: { secs: number; major: boolean }[] = [];
    const steps = Math.ceil(rulerTotalSecs / minorSecs);
    for (let i = 0; i <= steps; i++) {
      const secs = Number((i * minorSecs).toFixed(3));
      const isMajor = Math.abs(secs % majorSecs) < 0.001 || Math.abs((secs % majorSecs) - majorSecs) < 0.001;
      ticks.push({ secs, major: isMajor });
    }
    return ticks;
  }, [rulerTotalSecs, majorSecs, minorSecs]);

  const handleRulerPointer = (clientX: number) => {
    const el = rulerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const x = Math.max(0, clientX - rect.left);
    seekToTimelineTime(pxToTime(x, pxPerSec));
  };

  const activeCropTarget: NormalizedCrop = useMemo(() => {
    if (!activeClip) return { x: 0.1, y: 0.1, width: 0.8, height: 0.8 };
    if (cropMode === "ken_burns_start") {
      return activeClip.kenBurnsStart ?? { x: 0.05, y: 0.05, width: 0.9, height: 0.9 };
    }
    if (cropMode === "ken_burns_end") {
      return activeClip.kenBurnsEnd ?? { x: 0.18, y: 0.18, width: 0.64, height: 0.64 };
    }
    return activeClip.crop ?? { x: 0.08, y: 0.08, width: 0.84, height: 0.84 };
  }, [activeClip, cropMode]);

  const handleActiveCropChange = (next: NormalizedCrop) => {
    if (!activeClip) return;
    if (cropMode === "ken_burns_start") {
      updateClip(activeClip.id, {
        kenBurnsStart: next,
        kenBurnsEnd: activeClip.kenBurnsEnd ?? { x: 0.18, y: 0.18, width: 0.64, height: 0.64 },
      });
    } else if (cropMode === "ken_burns_end") {
      updateClip(activeClip.id, {
        kenBurnsEnd: next,
        kenBurnsStart: activeClip.kenBurnsStart ?? { x: 0.05, y: 0.05, width: 0.9, height: 0.9 },
      });
    } else {
      updateClip(activeClip.id, { crop: next });
    }
  };

  const handleRestoreDraft = useCallback(() => {
    if (!recoverableDraft) return;
    pushHistory();
    setClips(recoverableDraft.clips ?? []);
    setTransitions(recoverableDraft.transitions ?? []);
    setAudioTracks(recoverableDraft.audioTracks ?? []);
    setOverlays(recoverableDraft.overlays ?? []);
    setMediaOverlays(recoverableDraft.mediaOverlays ?? []);
    if (recoverableDraft.width) setWidth(recoverableDraft.width);
    if (recoverableDraft.height) setHeight(recoverableDraft.height);
    if (recoverableDraft.fps) setFps(recoverableDraft.fps);
    if (recoverableDraft.quality) setQuality(recoverableDraft.quality);
    if (recoverableDraft.codec) setCodec(recoverableDraft.codec);
    if (typeof recoverableDraft.useHardwareAccel === "boolean") {
      setUseHardwareAccel(recoverableDraft.useHardwareAccel);
    }
    if (recoverableDraft.branding) setBranding(recoverableDraft.branding);
    setActiveClipIdx(0);
    setClipLocalTime(0);
    setSelection(null);
    const hydratedPaths = new Set<string>();
    const hydrated: MediaBinAsset[] = [];
    for (const c of recoverableDraft.clips ?? []) {
      if (c.path && c.kind !== "title_card" && !hydratedPaths.has(c.path)) {
        hydratedPaths.add(c.path);
        hydrated.push({
          id: makeId("bin"),
          kind: c.kind === "image" ? "image" : "video",
          path: c.path,
          fileName: c.fileName || c.path.split(/[\\/]/).pop() || "Media",
          durationSecs: c.sourceDurationSecs ?? c.durationSecs,
          thumbnailDataUrl: c.filmstripUrl ?? null,
        });
      }
    }
    for (const a of recoverableDraft.audioTracks ?? []) {
      if (a.path && !hydratedPaths.has(a.path)) {
        hydratedPaths.add(a.path);
        hydrated.push({
          id: makeId("bin"),
          kind: "audio",
          path: a.path,
          fileName: a.label || a.path.split(/[\\/]/).pop() || "Audio",
          durationSecs: a.sourceDurationSecs,
          thumbnailDataUrl: null,
        });
      }
    }
    if (hydrated.length > 0) {
      setMediaBin((prev) => {
        const existing = new Set(prev.map((m) => m.path));
        return [...prev, ...hydrated.filter((h) => !existing.has(h.path))];
      });
    }
    setRecoverableDraft(null);
    setNotice("Restored auto-saved draft project.");
  }, [recoverableDraft, pushHistory]);

  const jumpToCut = useCallback(
    (dir: -1 | 1) => {
      const cuts = new Set<number>([0, Number(projectTotalSecs.toFixed(2))]);
      for (const item of layout.items) {
        cuts.add(Number(item.startSecs.toFixed(2)));
        cuts.add(Number(item.endSecs.toFixed(2)));
      }
      const sorted = Array.from(cuts).sort((a, b) => a - b);
      if (dir === -1) {
        const prev = [...sorted].reverse().find((t) => t < timelinePlayhead - 0.08);
        seekToTimelineTime(prev ?? 0);
      } else {
        const next = sorted.find((t) => t > timelinePlayhead + 0.08);
        seekToTimelineTime(next ?? projectTotalSecs);
      }
    },
    [layout.items, projectTotalSecs, timelinePlayhead, seekToTimelineTime]
  );

  return (
    <div className="fixed inset-0 z-50 flex flex-col bg-zinc-950 text-zinc-100">
      {/* Top Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-900/90 px-4 py-2">
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-500/20 text-indigo-400">
            <Clapperboard className="h-4 w-4" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">Wandel Video Editor Studio</h2>
            <p className="text-[10px] text-zinc-400">
              {clips.length} clip{clips.length === 1 ? "" : "s"} | {formatTimecode(layout.totalSecs)} | GPU Accelerated
            </p>
          </div>
          <div className="ml-2 flex items-center gap-1 border-l border-zinc-800 pl-2">
            <button
              type="button"
              disabled={undoStack.length === 0}
              onClick={handleUndo}
              title="Undo (Cmd+Z)"
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 disabled:opacity-30 cursor-pointer"
            >
              <Undo2 className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              disabled={redoStack.length === 0}
              onClick={handleRedo}
              title="Redo (Cmd+Shift+Z)"
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 disabled:opacity-30 cursor-pointer"
            >
              <Redo2 className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => void handleLoadProject()}
              title="Open .wandelproj.json project"
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 cursor-pointer"
            >
              <FolderOpen className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              disabled={clips.length === 0}
              onClick={() => void handleSaveProject()}
              title="Save .wandelproj.json project"
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 disabled:opacity-30 cursor-pointer"
            >
              <Save className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 text-xs">
          <select
            value={`${width}x${height}`}
            onChange={(e) => {
              const [w, h] = e.target.value.split("x").map(Number);
              setWidth(w);
              setHeight(h);
            }}
            className="rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-200"
          >
            {ASPECT_PRESETS.map((p) => (
              <option key={p.label} value={`${p.width}x${p.height}`}>
                {p.label}
              </option>
            ))}
          </select>
          <select
            value={fps}
            onChange={(e) => setFps(Number(e.target.value))}
            className="rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-200"
          >
            <option value={24}>24 fps</option>
            <option value={30}>30 fps</option>
            <option value={60}>60 fps</option>
          </select>
          <select
            value={quality}
            onChange={(e) => setQuality(e.target.value as ExportQuality)}
            className="rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-200"
          >
            <option value="fast_gpu">Fast GPU</option>
            <option value="high">High Quality</option>
            <option value="master">Master</option>
          </select>
          <select
            value={codec}
            onChange={(e) => setCodec(e.target.value as ExportCodec)}
            className="rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-200"
          >
            <option value="h264">H.264 MP4</option>
            <option value="h265">H.265 HEVC</option>
          </select>
          <label className="inline-flex items-center gap-1 text-[11px] text-zinc-300 cursor-pointer">
            <input
              type="checkbox"
              checked={useHardwareAccel}
              onChange={(e) => setUseHardwareAccel(e.target.checked)}
            />
            GPU
          </label>
          <label
            className="inline-flex items-center gap-1 text-[11px] text-indigo-300 cursor-pointer"
            title="Embed Wandel name & copyright metadata into exported video"
          >
            <input
              type="checkbox"
              checked={branding.embedWandelBranding}
              onChange={(e) =>
                setBranding((b) => ({ ...b, embedWandelBranding: e.target.checked }))
              }
            />
            Wandel ©
          </label>

          {exporting ? (
            <button
              type="button"
              onClick={() => void invoke("cancel_timeline_render")}
              className="inline-flex items-center gap-1.5 rounded-lg bg-red-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-red-500 cursor-pointer"
            >
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              Cancel ({Math.round(exportPercent)}%)
            </button>
          ) : (
            <button
              type="button"
              disabled={clips.length === 0}
              onClick={() => void handleExport()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
            >
              <Download className="h-3.5 w-3.5" />
              Export Video
            </button>
          )}
          <button
            type="button"
            onClick={() => setShowShortcutsHelp((s) => !s)}
            title="Video Editor Keyboard Shortcuts (?)"
            className={`rounded-lg p-1.5 cursor-pointer ${
              showShortcutsHelp
                ? "bg-indigo-600 text-white"
                : "text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
            }`}
          >
            <HelpCircle className="h-4 w-4" />
          </button>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* Export / Status Banner */}
      {(exporting || error || notice || busyMsg) && (
        <div className="border-b border-zinc-800 bg-zinc-900/70 px-4 py-1.5 text-xs flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 min-w-0">
            {exporting && (
              <>
                <Loader2 className="h-3.5 w-3.5 animate-spin text-indigo-400 shrink-0" />
                <span className="text-indigo-300">{exportStage}</span>
                <div className="w-40 h-1.5 rounded-full bg-zinc-800 overflow-hidden">
                  <div
                    className="h-full bg-indigo-500 transition-all duration-150"
                    style={{ width: `${exportPercent}%` }}
                  />
                </div>
              </>
            )}
            {busyMsg && <span className="text-zinc-300">{busyMsg}</span>}
            {error && <span className="text-red-400">{error}</span>}
            {notice && !error && <span className="text-emerald-400">{notice}</span>}
          </div>
          {(error || notice) && (
            <button
              type="button"
              onClick={() => {
                setError(null);
                setNotice(null);
              }}
              className="text-zinc-500 hover:text-zinc-300"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      )}

      {/* Auto-Save Draft Recovery Banner */}
      {recoverableDraft && (
        <div className="border-b border-amber-500/40 bg-amber-500/10 px-4 py-1.5 text-xs flex items-center justify-between gap-3">
          <span className="text-amber-200">
            Recovered an unsaved draft ({recoverableDraft.clips?.length ?? 0} video clip(s),{" "}
            {recoverableDraft.audioTracks?.length ?? 0} audio strip(s)).
          </span>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={handleRestoreDraft}
              className="rounded-md bg-amber-500 px-2.5 py-0.5 text-[11px] font-semibold text-zinc-950 hover:bg-amber-400 cursor-pointer"
            >
              Restore Draft
            </button>
            <button
              type="button"
              onClick={() => {
                setRecoverableDraft(null);
                try {
                  localStorage.removeItem(DRAFT_STORAGE_KEY);
                } catch {
                  // ignore
                }
              }}
              className="rounded-md border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-700 cursor-pointer"
            >
              Dismiss
            </button>
          </div>
        </div>
      )}

      {/* Hidden Audio Elements for Synchronized Track A1..An Playback */}
      {audioTracks.map((at) => (
        <audio
          key={at.id}
          ref={(el) => {
            audioRefs.current[at.id] = el;
          }}
          src={convertFileSrc(at.path)}
          crossOrigin="anonymous"
          preload="auto"
        />
      ))}

      {/* Upper 3-Panel Studio Workspace: Left Inspector | Middle Media Bin Grid | Top-Right Live Preview */}
      <div className="flex flex-1 min-h-0 overflow-hidden">
        {/* Movable Vertical Divider: Inspector <-> Media Grid */}
        <div
          onPointerDown={(e) => {
            e.preventDefault();
            dividerDragRef.current = {
              kind: "left",
              startPos: e.clientX,
              origSize: inspectorWidth,
            };
          }}
          title="Drag to resize Inspector panel"
          className="order-2 w-1.5 shrink-0 cursor-col-resize bg-zinc-900 hover:bg-indigo-500/70 active:bg-indigo-400 transition-colors border-r border-zinc-800"
        />

        {/* Middle Pane (order-3): Media Bin Content Grid (Browse, Filter, Click + or Drag to Timeline) */}
        <div className="order-3 flex-1 min-w-[200px] bg-zinc-950 flex flex-col">
          <div className="flex flex-wrap items-center justify-between gap-1.5 border-b border-zinc-800 bg-zinc-900/70 px-3 py-2">
            <div className="flex items-center gap-1.5">
              <Grid className="h-3.5 w-3.5 text-indigo-400" />
              <span className="text-xs font-semibold text-zinc-200">Media Grid</span>
              <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-400">
                {mediaBin.length}
              </span>
            </div>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => void handleImportToMediaBin()}
                className="inline-flex items-center gap-1 rounded-md bg-indigo-600 px-2 py-1 text-[10px] font-semibold text-white hover:bg-indigo-500 cursor-pointer"
                title="Import videos, photos, or audio files into the Media Grid"
              >
                <Plus className="h-3 w-3" />
                Import Media
              </button>
              <button
                type="button"
                onClick={handleAddTitleCard}
                className="inline-flex items-center gap-1 rounded-md border border-zinc-700 bg-zinc-800 px-2 py-1 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                title="Add Title Card to Video Line V1"
              >
                <Type className="h-3 w-3 text-sky-400" />
                Title
              </button>
              <button
                type="button"
                onClick={handleAddStyledTitle}
                className="inline-flex items-center gap-1 rounded-md border border-zinc-700 bg-zinc-800 px-2 py-1 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                title="Add Styled Caption / Lower Third to Track T1"
              >
                <Sparkles className="h-3 w-3 text-amber-400" />
                Caption
              </button>
            </div>
          </div>

          <div className="flex items-center gap-1.5 border-b border-zinc-800/80 px-3 py-1.5 bg-zinc-900/40">
            {(["all", "video", "image", "audio"] as const).map((tab) => (
              <button
                key={tab}
                type="button"
                onClick={() => setMediaBinFilter(tab)}
                className={`rounded-md px-2 py-0.5 text-[10px] font-medium capitalize cursor-pointer ${
                  mediaBinFilter === tab
                    ? "bg-indigo-600 text-white"
                    : "bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                }`}
              >
                {tab === "all" ? "All" : tab === "video" ? "Videos" : tab === "image" ? "Photos" : "Audio"}
              </button>
            ))}
            <div className="relative ml-auto flex-1 max-w-[170px]">
              <Search className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 h-3 w-3 text-zinc-500" />
              <input
                type="text"
                value={mediaBinSearch}
                onChange={(e) => setMediaBinSearch(e.target.value)}
                placeholder="Filter media..."
                className="w-full rounded-md border border-zinc-800 bg-zinc-900 pl-6 pr-2 py-0.5 text-[10px] text-zinc-200 placeholder:text-zinc-500"
              />
            </div>
          </div>

          <div className="flex-1 overflow-y-auto p-3">
            {filteredMediaBin.length === 0 ? (
              <div className="flex h-full flex-col items-center justify-center gap-2.5 text-center p-4">
                <Grid className="h-8 w-8 text-zinc-700" />
                <p className="text-xs text-zinc-400 max-w-xs">
                  Import videos, photos, and audio tracks here. Click <strong className="text-zinc-200">+</strong> or drag cards directly onto any Video or Audio line below.
                </p>
                <button
                  type="button"
                  onClick={() => void handleImportToMediaBin()}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-500/40 bg-indigo-600/20 px-3 py-1.5 text-xs font-medium text-indigo-300 hover:bg-indigo-600/30 cursor-pointer"
                >
                  <Plus className="h-3.5 w-3.5" />
                  Import Videos, Photos &amp; Audio
                </button>
              </div>
            ) : (
              <div className="grid grid-cols-2 lg:grid-cols-3 gap-2.5">
                {filteredMediaBin.map((asset) => (
                  <div
                    key={asset.id}
                    draggable
                    onDragStart={(e) => {
                      e.dataTransfer.setData("text/wandel-bin-id", asset.id);
                      e.dataTransfer.effectAllowed = "copy";
                      setDraggingBinAssetId(asset.id);
                    }}
                    onDragEnd={() => {
                      setDraggingBinAssetId(null);
                      setDropTargetLane(null);
                      setDropTargetTime(null);
                    }}
                    className="group relative flex flex-col overflow-hidden rounded-lg border border-zinc-800 bg-zinc-900/90 hover:border-indigo-500/60 transition cursor-grab active:cursor-grabbing"
                  >
                    <div className="relative aspect-video w-full bg-zinc-950 flex items-center justify-center overflow-hidden">
                      {asset.thumbnailDataUrl ? (
                        <img
                          src={asset.thumbnailDataUrl}
                          alt={asset.fileName}
                          className="h-full w-full object-cover"
                        />
                      ) : asset.kind === "audio" ? (
                        <div className="flex flex-col items-center gap-1 text-emerald-400">
                          <Music className="h-6 w-6" />
                          <span className="text-[9px] font-mono uppercase">Audio</span>
                        </div>
                      ) : (
                        <Film className="h-6 w-6 text-zinc-600" />
                      )}
                      <span
                        className={`absolute left-1 top-1 rounded px-1 py-0.5 text-[8px] font-bold uppercase ${
                          asset.kind === "audio"
                            ? "bg-emerald-600/90 text-white"
                            : asset.kind === "image"
                            ? "bg-sky-600/90 text-white"
                            : "bg-indigo-600/90 text-white"
                        }`}
                      >
                        {asset.kind}
                      </span>
                      {asset.durationSecs != null && (
                        <span className="absolute right-1 bottom-1 rounded bg-black/80 px-1 py-0.5 font-mono text-[9px] text-zinc-200">
                          {asset.durationSecs.toFixed(1)}s
                        </span>
                      )}
                    </div>
                    <div className="p-1.5 space-y-1">
                      <div className="truncate text-[10px] font-medium text-zinc-200" title={asset.fileName}>
                        {asset.fileName}
                      </div>
                      <div className="flex items-center gap-1">
                        {asset.kind === "audio" ? (
                          <button
                            type="button"
                            onClick={() => void addBinAssetToTimeline(asset, 1)}
                            className="flex-1 rounded bg-emerald-600/25 border border-emerald-500/40 px-1.5 py-0.5 text-[9px] font-semibold text-emerald-300 hover:bg-emerald-600/40 cursor-pointer"
                          >
                            + Audio Line
                          </button>
                        ) : (
                          <>
                            <button
                              type="button"
                              onClick={() => void addBinAssetToTimeline(asset, "v1")}
                              className="flex-1 rounded bg-indigo-600/25 border border-indigo-500/40 px-1.5 py-0.5 text-[9px] font-semibold text-indigo-300 hover:bg-indigo-600/40 cursor-pointer"
                            >
                              + V1 Line
                            </button>
                            <button
                              type="button"
                              onClick={() => void addBinAssetToTimeline(asset, "v2")}
                              className="rounded bg-cyan-600/20 border border-cyan-500/40 px-1.5 py-0.5 text-[9px] font-semibold text-cyan-300 hover:bg-cyan-600/35 cursor-pointer"
                              title="Add as Picture-in-Picture / B-Roll Overlay on V2"
                            >
                              + V2
                            </button>
                          </>
                        )}
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        {/* Movable Vertical Divider: Media Grid <-> Top-Right Preview */}
        <div
          onPointerDown={(e) => {
            e.preventDefault();
            dividerDragRef.current = {
              kind: "right",
              startPos: e.clientX,
              origSize: previewWidth,
            };
          }}
          title="Drag to resize Preview panel"
          className="order-4 w-1.5 shrink-0 cursor-col-resize bg-zinc-900 hover:bg-indigo-500/70 active:bg-indigo-400 transition-colors border-l border-zinc-800"
        />

        {/* Top-Right Pane (order-5): Live Preview Monitor + Dedicated Preview Control Menu */}
        <div
          style={{ width: `${previewWidth}px` }}
          className="order-5 min-w-[300px] shrink-0 flex flex-col bg-black/90"
        >
          {/* Dedicated Video Preview Control Menu Bar */}
          <div className="relative flex items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-900/90 px-3 py-1.5 text-[11px]">
            <div className="flex items-center gap-2 min-w-0">
              <span className="font-semibold text-zinc-200 truncate">Preview</span>
              <span className="rounded bg-zinc-800 px-1.5 py-0.5 font-mono text-[9px] text-zinc-400">
                {width}x{height} · {fps}fps
              </span>
            </div>
            <div className="flex items-center gap-1 shrink-0">
              <select
                value={previewSpeed}
                onChange={(e) => setPreviewSpeed(Number(e.target.value))}
                title="Preview playback speed (does not change exported clip speed)"
                className="rounded border border-zinc-700 bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-200 cursor-pointer"
              >
                <option value={0.5}>0.5x</option>
                <option value={1}>1x</option>
                <option value={1.5}>1.5x</option>
                <option value={2}>2x</option>
              </select>
              <button
                type="button"
                onClick={() => setPreviewLoop((l) => !l)}
                title="Toggle Loop Playback"
                className={`rounded border p-1 cursor-pointer ${
                  previewLoop
                    ? "border-indigo-500 bg-indigo-600/30 text-indigo-300"
                    : "border-zinc-700 bg-zinc-800 text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <Repeat className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => setPreviewMuted((m) => !m)}
                title="Master Preview Mute (does not mute export)"
                className={`rounded border p-1 cursor-pointer ${
                  previewMuted
                    ? "border-red-500 bg-red-500/20 text-red-300"
                    : "border-zinc-700 bg-zinc-800 text-zinc-300 hover:text-zinc-100"
                }`}
              >
                {previewMuted ? <VolumeX className="h-3 w-3" /> : <Volume2 className="h-3 w-3" />}
              </button>
              <button
                type="button"
                onClick={() => setPreviewMenuOpen((o) => !o)}
                title="Preview Monitor Display & Overlay Options"
                className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-medium cursor-pointer ${
                  previewMenuOpen
                    ? "border-indigo-500 bg-indigo-600 text-white"
                    : "border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                }`}
              >
                <Settings2 className="h-3 w-3" />
                View
              </button>
            </div>

            {previewMenuOpen && (
              <div
                onPointerDown={(e) => e.stopPropagation()}
                className="absolute right-3 top-9 z-40 w-52 rounded-xl border border-zinc-700 bg-zinc-900/95 p-2 text-[11px] text-zinc-200 shadow-2xl backdrop-blur-md space-y-2"
              >
                <div className="flex items-center justify-between">
                  <span className="text-zinc-400">Scale Mode</span>
                  <div className="flex rounded-md border border-zinc-700 overflow-hidden">
                    <button
                      type="button"
                      onClick={() => setPreviewFitMode("contain")}
                      className={`px-2 py-0.5 text-[10px] cursor-pointer ${
                        previewFitMode === "contain"
                          ? "bg-indigo-600 text-white font-semibold"
                          : "bg-zinc-800 text-zinc-400"
                      }`}
                    >
                      Fit
                    </button>
                    <button
                      type="button"
                      onClick={() => setPreviewFitMode("cover")}
                      className={`px-2 py-0.5 text-[10px] cursor-pointer ${
                        previewFitMode === "cover"
                          ? "bg-indigo-600 text-white font-semibold"
                          : "bg-zinc-800 text-zinc-400"
                      }`}
                    >
                      Fill
                    </button>
                  </div>
                </div>
                <label className="flex items-center justify-between cursor-pointer">
                  <span>Rule of Thirds Grid</span>
                  <input
                    type="checkbox"
                    checked={previewShowGrid}
                    onChange={(e) => setPreviewShowGrid(e.target.checked)}
                  />
                </label>
                <label className="flex items-center justify-between cursor-pointer">
                  <span>9:16 Safe Zone</span>
                  <input
                    type="checkbox"
                    checked={showSafeZone}
                    onChange={(e) => setShowSafeZone(e.target.checked)}
                  />
                </label>
                <label className="flex items-center justify-between cursor-pointer">
                  <span>Show Track V2 Overlays</span>
                  <input
                    type="checkbox"
                    checked={previewShowV2}
                    onChange={(e) => setPreviewShowV2(e.target.checked)}
                  />
                </label>
                <label className="flex items-center justify-between cursor-pointer">
                  <span>Show Track T1 Captions</span>
                  <input
                    type="checkbox"
                    checked={previewShowT1}
                    onChange={(e) => setPreviewShowT1(e.target.checked)}
                  />
                </label>
                {activeClip && activeClip.kind !== "title_card" && (
                  <button
                    type="button"
                    onClick={() => {
                      setPreviewMenuOpen(false);
                      void handleSaveCurrentFrame();
                    }}
                    className="w-full rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-center text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  >
                    Save Snapshot Frame (PNG)
                  </button>
                )}
              </div>
            )}
          </div>
          {/* Direct-Drag Crop Studio Toolbar (visible when Crop Mode is active) */}
          {cropMode !== "off" && activeClip && activeClip.kind !== "title_card" && (
            <div className="border-b border-zinc-800 bg-zinc-900/95 px-3 py-2 space-y-1.5">
              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                <div className="flex items-center gap-1.5">
                  <span className="font-semibold text-indigo-300 mr-1">Crop Mode:</span>
                  <button
                    type="button"
                    onClick={() => {
                      updateClip(activeClip.id, {
                        crop: null,
                        kenBurnsStart: null,
                        kenBurnsEnd: null,
                      });
                      setCropMode("off");
                    }}
                    className="rounded-md border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-zinc-300 hover:bg-zinc-700 cursor-pointer"
                  >
                    Fit (Reset)
                  </button>
                  <button
                    type="button"
                    onClick={() => setCropMode("fill")}
                    className={`rounded-md border px-2 py-0.5 cursor-pointer ${
                      cropMode === "fill"
                        ? "border-indigo-400 bg-indigo-600 text-white font-semibold"
                        : "border-zinc-700 bg-zinc-800 text-zinc-300"
                    }`}
                  >
                    Crop to Fill
                  </button>
                  <button
                    type="button"
                    onClick={() => setCropMode("ken_burns_start")}
                    className={`rounded-md border px-2 py-0.5 cursor-pointer ${
                      cropMode === "ken_burns_start"
                        ? "border-emerald-400 bg-emerald-600 text-white font-semibold"
                        : "border-zinc-700 bg-zinc-800 text-emerald-300"
                    }`}
                  >
                    Ken Burns Start
                  </button>
                  <button
                    type="button"
                    onClick={() => setCropMode("ken_burns_end")}
                    className={`rounded-md border px-2 py-0.5 cursor-pointer ${
                      cropMode === "ken_burns_end"
                        ? "border-rose-400 bg-rose-600 text-white font-semibold"
                        : "border-zinc-700 bg-zinc-800 text-rose-300"
                    }`}
                  >
                    Ken Burns End
                  </button>
                  {(cropMode === "ken_burns_start" || cropMode === "ken_burns_end") && (
                    <button
                      type="button"
                      onClick={() =>
                        updateClip(activeClip.id, {
                          kenBurnsStart: activeClip.kenBurnsEnd ?? { x: 0.18, y: 0.18, width: 0.64, height: 0.64 },
                          kenBurnsEnd: activeClip.kenBurnsStart ?? { x: 0.05, y: 0.05, width: 0.9, height: 0.9 },
                        })
                      }
                      className="rounded-md border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-amber-300 hover:bg-zinc-700 cursor-pointer"
                    >
                      Swap Start/End
                    </button>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => setCropMode("off")}
                  className="rounded-md bg-indigo-600 px-2.5 py-0.5 font-semibold text-white hover:bg-indigo-500 cursor-pointer"
                >
                  Done
                </button>
              </div>
              <CropToolbar
                crop={activeCropTarget}
                onChange={handleActiveCropChange}
                mediaWidth={width}
                mediaHeight={height}
                aspectLock={cropAspectLock}
                onAspectLockChange={setCropAspectLock}
                sizeLocked={cropSizeLocked}
                onSizeLockedChange={setCropSizeLocked}
                guideMode={cropGuideMode}
                onGuideModeChange={setCropGuideMode}
                evenAlign={true}
              />
            </div>
          )}

          <div className="flex-1 flex items-center justify-center p-4 min-h-0 relative overflow-hidden">
            {!activeClip ? (
              <div className="flex flex-col items-center gap-3 text-center max-w-sm">
                <Film className="h-10 w-10 text-zinc-700" />
                <p className="text-sm font-medium text-zinc-300">
                  Add videos, photos, or title cards to start editing
                </p>
                <button
                  type="button"
                  onClick={() => void handleAddVideosOrPhotos()}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 cursor-pointer"
                >
                  <Plus className="h-4 w-4" />
                  Add Videos / Photos
                </button>
              </div>
            ) : (
              <div
                className={`relative inline-flex max-h-full max-w-full overflow-hidden rounded-lg transition-all duration-200 ${
                  activeTransitionStyle === "fadeblack"
                    ? "brightness-0"
                    : activeTransitionStyle === "fadewhite"
                    ? "brightness-200 opacity-50"
                    : activeTransitionStyle === "zoomin"
                    ? "scale-105 opacity-70"
                    : activeTransitionStyle === "hblur"
                    ? "blur-sm opacity-60"
                    : activeTransitionStyle?.includes("left")
                    ? "-translate-x-4 opacity-70"
                    : activeTransitionStyle?.includes("right")
                    ? "translate-x-4 opacity-70"
                    : activeTransitionStyle
                    ? "opacity-45"
                    : "opacity-100"
                }`}
              >
                {activeClip.kind === "video" ? (
                  <video
                    key={activeClip.id}
                    ref={videoRef}
                    src={convertFileSrc(activeClip.path)}
                    onLoadedMetadata={() => {
                      if (!videoRef.current) return;
                      const pending = pendingSeekRef.current;
                      const seekT =
                        pending && pending.clipId === activeClip.id
                          ? pending.mediaTime
                          : computeMediaTimeForClip(activeClip, clipLocalTime);
                      videoRef.current.currentTime = Math.max(0, seekT);
                      if (isPlaying) {
                        void videoRef.current.play().catch(() => {});
                        syncAllAuxiliaryMedia(timelinePlayhead, true, true);
                      }
                    }}
                    onSeeked={() => {
                      if (pendingSeekRef.current?.clipId === activeClip.id) {
                        pendingSeekRef.current = null;
                      }
                    }}
                    onTimeUpdate={handleVideoTimeUpdate}
                    onClick={cropMode !== "off" ? undefined : togglePlay}
                    style={{
                      filter: activePreviewCss === "none" ? undefined : activePreviewCss,
                      clipPath:
                        cropMode === "off" && activeClip.crop
                          ? `inset(${(activeClip.crop.y * 100).toFixed(2)}% ${(
                              (1 - activeClip.crop.x - activeClip.crop.width) *
                              100
                            ).toFixed(2)}% ${(
                              (1 - activeClip.crop.y - activeClip.crop.height) *
                              100
                            ).toFixed(2)}% ${(activeClip.crop.x * 100).toFixed(2)}%)`
                          : undefined,
                      transform:
                        activeClip.rotate || activeClip.flipH || activeClip.flipV
                          ? `rotate(${activeClip.rotate}deg) scale(${activeClip.flipH ? -1 : 1}, ${
                              activeClip.flipV ? -1 : 1
                            })`
                          : undefined,
                    }}
                    className={`max-h-[42vh] max-w-full rounded-lg cursor-pointer ${
                      previewFitMode === "cover" ? "object-cover w-full h-[38vh]" : "object-contain"
                    }`}
                  />
                ) : activeClip.kind === "image" ? (
                  <img
                    src={convertFileSrc(activeClip.path)}
                    alt={activeClip.fileName ?? "Photo"}
                    style={{
                      filter: activePreviewCss === "none" ? undefined : activePreviewCss,
                    }}
                    className={`max-h-[42vh] max-w-full rounded-lg ${
                      previewFitMode === "cover" ? "object-cover w-full h-[38vh]" : "object-contain"
                    }`}
                  />
                ) : (
                  <div
                    className="flex h-[36vh] w-[58vh] flex-col items-center justify-center rounded-lg px-8 text-center"
                    style={{ backgroundColor: activeClip.bgHex ?? "#0f172a" }}
                  >
                    <div
                      className="mb-3 h-1 w-16 rounded-full"
                      style={{ backgroundColor: activeClip.accentHex ?? "#6366f1" }}
                    />
                    <div className="text-2xl font-bold text-white">
                      {activeClip.titleText || "Title"}
                    </div>
                    {activeClip.subtitleText && (
                      <div className="mt-1.5 text-sm text-zinc-300">{activeClip.subtitleText}</div>
                    )}
                  </div>
                )}

                {activeClip.vignette && (
                  <div
                    className="pointer-events-none absolute inset-0 rounded-lg"
                    style={{
                      background:
                        "radial-gradient(circle, rgba(0,0,0,0) 48%, rgba(0,0,0,0.68) 100%)",
                    }}
                  />
                )}

                {/* Live Track V2: Picture-in-Picture, B-Roll Video & Logo Overlays */}
                {previewShowV2 &&
                  mediaOverlays
                    .filter(
                    (m) =>
                      m.path &&
                      timelinePlayhead >= m.startSecs &&
                      timelinePlayhead <= m.endSecs
                  )
                  .map((m) => (
                    <div
                      key={m.id}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelection({ type: "media_overlay", id: m.id });
                      }}
                      style={{
                        left: `${m.x * 100}%`,
                        top: `${m.y * 100}%`,
                        width: `${m.scalePercent}%`,
                        opacity: m.opacity,
                      }}
                      className={`absolute z-10 overflow-hidden rounded-md shadow-xl cursor-pointer ${
                        selection?.type === "media_overlay" && selection.id === m.id
                          ? "ring-2 ring-cyan-400"
                          : "ring-1 ring-white/20"
                      }`}
                    >
                      {m.kind === "video" ? (
                        <video
                          ref={(el) => {
                            mediaOverlayVideoRefs.current[m.id] = el;
                          }}
                          src={convertFileSrc(m.path)}
                          muted={m.muted}
                          playsInline
                          className="w-full h-auto block"
                        />
                      ) : (
                        <img
                          src={convertFileSrc(m.path)}
                          alt={m.fileName ?? "Overlay"}
                          className="w-full h-auto block"
                        />
                      )}
                    </div>
                  ))}

                {/* Live Track T1: Styled Title / Caption Overlays */}
                {previewShowT1 &&
                  overlays
                    .filter(
                    (o) =>
                      o.text.trim() &&
                      timelinePlayhead >= o.startSecs &&
                      timelinePlayhead <= o.endSecs
                  )
                  .map((o) => {
                    const pos = o.position ?? "bottom";
                    const posClass =
                      pos === "top"
                        ? "top-4 inset-x-4 justify-center"
                        : pos === "center"
                        ? "inset-0 items-center justify-center"
                        : pos === "lower_third"
                        ? "bottom-6 left-4 justify-start"
                        : "bottom-4 inset-x-4 justify-center";
                    return (
                      <div
                        key={o.id}
                        className={`pointer-events-none absolute z-20 flex ${posClass}`}
                      >
                        <span
                          style={{
                            color: o.colorHex ?? "#ffffff",
                            backgroundColor: o.bgHex ?? "#0f172a",
                            opacity: o.opacity ?? 0.92,
                            fontSize: `${Math.max(11, Math.round((o.fontSize ?? 36) * 0.42))}px`,
                          }}
                          className={`rounded-lg px-3 py-1 font-semibold shadow-lg ${
                            pos === "lower_third" ? "border-l-4 border-indigo-400" : ""
                          }`}
                        >
                          {o.text}
                        </span>
                      </div>
                    );
                  })}

                {/* Optional Rule of Thirds Composition Grid */}
                {previewShowGrid && (
                  <div className="pointer-events-none absolute inset-0 z-20">
                    <div className="absolute inset-y-0 left-1/3 w-px bg-white/30" />
                    <div className="absolute inset-y-0 left-2/3 w-px bg-white/30" />
                    <div className="absolute inset-x-0 top-1/3 h-px bg-white/30" />
                    <div className="absolute inset-x-0 top-2/3 h-px bg-white/30" />
                  </div>
                )}

                {/* Optional 9:16 Reels / TikTok / Shorts Safe-Zone Guide */}
                {showSafeZone && (
                  <div className="pointer-events-none absolute inset-0 z-20">
                    <div
                      className="absolute border border-dashed border-amber-400/80 bg-amber-400/5"
                      style={{ top: "14%", bottom: "22%", left: "6%", right: "18%" }}
                    >
                      <span className="absolute -top-4 left-1 rounded bg-amber-500/90 px-1 text-[8px] font-bold text-zinc-950">
                        9:16 SAFE ZONE
                      </span>
                    </div>
                  </div>
                )}

                {cropMode !== "off" && activeClip && (
                  <InteractiveCropOverlay
                    crop={activeCropTarget}
                    onChange={handleActiveCropChange}
                    mediaWidth={width}
                    mediaHeight={height}
                    aspectLock={cropAspectLock}
                    sizeLocked={cropSizeLocked}
                    guideMode={cropGuideMode}
                    evenAlign={true}
                  />
                )}
              </div>
            )}
          </div>

          {/* Transport & Precision Controls Bar */}
          <div className="flex items-center justify-between border-t border-zinc-800 bg-zinc-900/90 px-4 py-1.5">
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => seekToTimelineTime(0)}
                disabled={clips.length === 0 && audioTracks.length === 0}
                className="flex h-7 w-7 items-center justify-center rounded-lg border border-zinc-700 bg-zinc-800 text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Jump to Start (00:00)"
              >
                <SkipBack className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => jumpToCut(-1)}
                disabled={clips.length === 0 && audioTracks.length === 0}
                className="flex h-7 px-1.5 items-center justify-center rounded-lg border border-zinc-700 bg-zinc-800 text-[10px] text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Previous Cut Point"
              >
                <ArrowLeft className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={togglePlay}
                disabled={clips.length === 0 && audioTracks.length === 0}
                className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-600 text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
                title="Play / Pause (Space)"
              >
                {isPlaying ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4 ml-0.5" />}
              </button>
              <button
                type="button"
                onClick={() => jumpToCut(1)}
                disabled={clips.length === 0 && audioTracks.length === 0}
                className="flex h-7 px-1.5 items-center justify-center rounded-lg border border-zinc-700 bg-zinc-800 text-[10px] text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Next Cut Point"
              >
                <ArrowRight className="h-3 w-3" />
              </button>
              <button
                type="button"
                onClick={() => seekToTimelineTime(projectTotalSecs)}
                disabled={clips.length === 0 && audioTracks.length === 0}
                className="flex h-7 w-7 items-center justify-center rounded-lg border border-zinc-700 bg-zinc-800 text-zinc-300 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Jump to End"
              >
                <SkipForward className="h-3.5 w-3.5" />
              </button>
              <span className="rounded bg-zinc-950 border border-zinc-800 px-2 py-0.5 font-mono text-xs text-rose-400 font-semibold">
                {formatTimecode(timelinePlayhead)}
              </span>
              <span className="font-mono text-[11px] text-zinc-500">
                / {formatTimecode(projectTotalSecs)}
              </span>
              {audioTracks.length > 0 && (
                <div
                  className="ml-1 flex items-center gap-1.5 rounded-lg border border-emerald-500/30 bg-zinc-950 px-2 py-0.5"
                  title="Live Voice Equalizer Spectrum"
                >
                  <Sliders className="h-3 w-3 text-emerald-400" />
                  <canvas
                    ref={eqCanvasRef}
                    width={120}
                    height={20}
                    className="h-5 w-[120px]"
                  />
                </div>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-1">
              <button
                type="button"
                disabled={clips.length === 0 && audioTracks.length === 0}
                onClick={handleSplitAtPlayhead}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[10px] font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title={`Split selected ${selection?.type === "audio" ? "audio" : "video"} at playhead (S)`}
              >
                <Scissors className="h-3 w-3 text-amber-400" />
                Split {selection?.type === "audio" ? "Audio" : "Video"} (S)
              </button>
              <button
                type="button"
                disabled={clips.length === 0 && audioTracks.length === 0}
                onClick={() => trimTargetEdgeAtTime(timelinePlayhead, "start")}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[10px] font-medium text-emerald-300 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Trim Start of selected Video or Audio to playhead ([ or I)"
              >
                Trim In ([)
              </button>
              <button
                type="button"
                disabled={clips.length === 0 && audioTracks.length === 0}
                onClick={() => trimTargetEdgeAtTime(timelinePlayhead, "end")}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[10px] font-medium text-amber-300 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Trim End of selected Video or Audio to playhead (] or O)"
              >
                Trim Out (])
              </button>
              {activeClip?.kind === "video" && (
                <>
                  <button
                    type="button"
                    onClick={() => void handleDetachAudioInline(activeClip)}
                    className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] font-medium text-emerald-300 hover:bg-emerald-500/25 cursor-pointer"
                    title="Instantly detach audio onto Track A1 with waveform for independent trimming (D)"
                  >
                    <Music className="h-3.5 w-3.5" />
                    Detach Audio (D)
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleFreezeFrameAtPlayhead()}
                    className="inline-flex items-center gap-1 rounded-lg border border-sky-500/40 bg-sky-500/15 px-2.5 py-1 text-[11px] font-medium text-sky-300 hover:bg-sky-500/25 cursor-pointer"
                    title="Insert a 2.5s Freeze Frame still at the playhead cursor (F)"
                  >
                    <Snowflake className="h-3.5 w-3.5" />
                    Freeze (F)
                  </button>
                </>
              )}
              {activeClip && (
                <button
                  type="button"
                  onClick={handleDuplicateSelectedClip}
                  className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  title="Duplicate selected clip (Cmd+D)"
                >
                  <Copy className="h-3.5 w-3.5 text-zinc-300" />
                </button>
              )}
              {activeClip && activeClip.kind !== "title_card" && (
                <>
                  <button
                    type="button"
                    onClick={() => setCropMode((m) => (m === "off" ? "fill" : "off"))}
                    className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium cursor-pointer ${
                      cropMode !== "off" || activeClip.crop || activeClip.kenBurnsStart
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                    }`}
                    title="Flexible direct-drag Crop to Fill & Ken Burns Start/End boxes (C)"
                  >
                    <Crop className="h-3.5 w-3.5" />
                    {cropMode !== "off" ? "Done Crop" : "Crop / Ken Burns (C)"}
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowSafeZone((s) => !s)}
                    className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-medium cursor-pointer ${
                      showSafeZone
                        ? "border-amber-500 bg-amber-500/20 text-amber-300"
                        : "border-zinc-700 bg-zinc-800 text-zinc-300 hover:bg-zinc-700"
                    }`}
                    title="Toggle 9:16 Reels / TikTok / Shorts Safe-Zone Guide"
                  >
                    <Smartphone className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleSaveCurrentFrame()}
                    className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[11px] font-medium text-zinc-300 hover:bg-zinc-700 cursor-pointer"
                    title="Save current video frame as PNG snapshot"
                  >
                    <Camera className="h-3.5 w-3.5" />
                  </button>
                </>
              )}
            </div>
          </div>
        </div>

        {/* Left Pane (order-1): Context Inspector */}
        <div
          style={{ width: `${inspectorWidth}px` }}
          className="order-1 shrink-0 bg-zinc-950 overflow-y-auto p-3.5 space-y-3.5"
        >
          {selectedTransition && selection?.type === "transition" ? (
            <div className="space-y-3">
              <div className="flex items-center justify-between">
                <h3 className="text-xs font-semibold text-violet-300 flex items-center gap-1.5">
                  <Sparkles className="h-4 w-4" />
                  Transition #{selection.index + 1}
                </h3>
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => {
                      pushHistory();
                      setTransitions((prev) =>
                        prev.map(() => ({
                          kind: selectedTransition.kind,
                          durationSecs: selectedTransition.durationSecs,
                        }))
                      );
                    }}
                    className="rounded border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  >
                    Apply All
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      const pool = top10Transitions.length > 0 ? top10Transitions : transitionCatalog;
                      if (pool.length === 0) return;
                      pushHistory();
                      setTransitions((prev) =>
                        prev.map((t) => ({
                          ...t,
                          kind: pool[Math.floor(Math.random() * pool.length)].id,
                        }))
                      );
                    }}
                    className="inline-flex items-center gap-1 rounded border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  >
                    <Shuffle className="h-3 w-3" />
                    Mix
                  </button>
                </div>
              </div>

              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Duration ({selectedTransition.durationSecs.toFixed(2)}s)
                </span>
                <input
                  type="range"
                  min={0.15}
                  max={2.5}
                  step={0.05}
                  value={selectedTransition.durationSecs}
                  onChange={(e) => {
                    const dur = Number(e.target.value);
                    setTransitions((prev) =>
                      prev.map((t, i) =>
                        i === selection.index ? { ...t, durationSecs: dur } : t
                      )
                    );
                  }}
                  className="accent-violet-500"
                />
              </label>

              <div className="space-y-1.5">
                <div className="flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider text-amber-400">
                  <span>Top 10 World-Class Transitions</span>
                  <button
                    type="button"
                    onClick={() => {
                      pushHistory();
                      setTransitions((prev) =>
                        prev.map((t, i) =>
                          i === selection.index ? { ...t, kind: "none" } : t
                        )
                      );
                    }}
                    className="text-zinc-400 hover:text-zinc-200 normal-case cursor-pointer"
                  >
                    Hard Cut
                  </button>
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  {top10Transitions.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => {
                        pushHistory();
                        setTransitions((prev) =>
                          prev.map((tr, i) =>
                            i === selection.index ? { ...tr, kind: t.id } : tr
                          )
                        );
                      }}
                      className={`rounded-lg border px-2 py-1.5 text-left text-[11px] transition cursor-pointer ${
                        selectedTransition.kind === t.id
                          ? "border-violet-500 bg-violet-600/25 text-violet-200 font-semibold"
                          : "border-zinc-800 bg-zinc-900 text-zinc-300 hover:border-zinc-700"
                      }`}
                    >
                      <div className="truncate">{t.label}</div>
                    </button>
                  ))}
                </div>
              </div>

              <div className="space-y-1.5 pt-2 border-t border-zinc-800">
                <input
                  type="text"
                  value={transitionSearch}
                  onChange={(e) => setTransitionSearch(e.target.value)}
                  placeholder={`Search all ${transitionCatalog.length} transitions...`}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500"
                />
                <div className="max-h-48 overflow-y-auto space-y-1 pr-1">
                  {filteredTransitions.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => {
                        pushHistory();
                        setTransitions((prev) =>
                          prev.map((tr, i) =>
                            i === selection.index ? { ...tr, kind: t.id } : tr
                          )
                        );
                      }}
                      className={`w-full flex items-center justify-between rounded-md px-2 py-1 text-left text-[11px] cursor-pointer ${
                        selectedTransition.kind === t.id
                          ? "bg-violet-600 text-white font-semibold"
                          : "text-zinc-300 hover:bg-zinc-900"
                      }`}
                    >
                      <span className="truncate">{t.label}</span>
                      <span className="text-[9px] opacity-60 ml-2 shrink-0">{t.category}</span>
                    </button>
                  ))}
                </div>
              </div>
            </div>
          ) : selectedAudio ? (
            <div className="space-y-3">
              <div className="flex items-center justify-between">
                <h3 className="text-xs font-semibold text-emerald-400 flex items-center gap-1.5">
                  <Music className="h-4 w-4" />
                  Audio Track Inspector
                </h3>
                <button
                  type="button"
                  onClick={() => {
                    pushHistory();
                    if (selectedAudio.linkedClipId) {
                      setClips((prev) =>
                        prev.map((c) =>
                          c.id === selectedAudio.linkedClipId ? { ...c, muted: false } : c
                        )
                      );
                    }
                    setAudioTracks((prev) => prev.filter((a) => a.id !== selectedAudio.id));
                    setSelection(null);
                  }}
                  title="Delete audio strip (restores original clip audio if detached)"
                  className="text-red-400 hover:text-red-300 cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
              <div className="truncate text-xs font-medium text-zinc-200">{selectedAudio.label}</div>
              <p className="text-[10px] text-zinc-500">
                Drag left/right to move in time, up/down to switch lanes, or use Alt+Arrows to nudge.
              </p>
              <div className="grid grid-cols-2 gap-1.5 text-[10px]">
                <button
                  type="button"
                  onClick={() => syncAudioToActiveVideo(selectedAudio.id, false)}
                  className="rounded-md border border-indigo-500/40 bg-indigo-500/15 px-2 py-1 text-indigo-200 hover:bg-indigo-500/25 cursor-pointer"
                  title="Align audio start to active V1 video clip start"
                >
                  Match Video Start
                </button>
                <button
                  type="button"
                  onClick={() => syncAudioToActiveVideo(selectedAudio.id, true)}
                  className="rounded-md border border-emerald-500/40 bg-emerald-500/15 px-2 py-1 text-emerald-200 hover:bg-emerald-500/25 cursor-pointer"
                  title="Align start AND trim audio to match active V1 video duration"
                >
                  Match Video Length
                </button>
                <button
                  type="button"
                  onClick={() => {
                    pushHistory();
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id
                          ? { ...a, startAtSecs: Number(timelinePlayhead.toFixed(2)) }
                          : a
                      )
                    );
                  }}
                  className="rounded-md border border-zinc-700 bg-zinc-800 px-2 py-1 text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                >
                  Snap to Playhead
                </button>
                <select
                  value={resolveAudioTrackLane(selectedAudio)}
                  onChange={(e) => {
                    const lane = Number(e.target.value);
                    pushHistory();
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id ? { ...a, laneIndex: lane } : a
                      )
                    );
                  }}
                  className="rounded-md border border-zinc-700 bg-zinc-900 px-1.5 py-1 text-zinc-200"
                  title="Assign audio strip to a specific Audio Line"
                >
                  {Array.from({ length: explicitAudioLaneCount }, (_, i) => (
                    <option key={i} value={i}>
                      {i === 0 ? "Line A1 (Extracted)" : `Line A${i + 1}`}
                    </option>
                  ))}
                </select>
              </div>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Start Position ({selectedAudio.startAtSecs.toFixed(2)}s)
                </span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(10, layout.totalSecs)}
                  step={0.1}
                  value={selectedAudio.startAtSecs}
                  onChange={(e) =>
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id
                          ? { ...a, startAtSecs: Number(e.target.value) }
                          : a
                      )
                    )
                  }
                  className="accent-emerald-500"
                />
              </label>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-emerald-400">
                  Audio Trim In ({selectedAudio.trimInSecs.toFixed(2)}s)
                </span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(1, selectedAudio.sourceDurationSecs ?? 60)}
                  step={0.1}
                  value={selectedAudio.trimInSecs}
                  onChange={(e) =>
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id
                          ? { ...a, trimInSecs: Number(e.target.value) }
                          : a
                      )
                    )
                  }
                  className="accent-emerald-500"
                />
              </label>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-amber-400">
                  Audio Trim Out ({selectedAudio.trimOutSecs.toFixed(2)}s)
                </span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(1, selectedAudio.sourceDurationSecs ?? 60)}
                  step={0.1}
                  value={selectedAudio.trimOutSecs}
                  onChange={(e) =>
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id
                          ? { ...a, trimOutSecs: Number(e.target.value) }
                          : a
                      )
                    )
                  }
                  className="accent-amber-500"
                />
              </label>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Volume ({Math.round(selectedAudio.volume * 100)}%)
                </span>
                <input
                  type="range"
                  min={0}
                  max={2}
                  step={0.05}
                  value={selectedAudio.volume}
                  onChange={(e) =>
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id
                          ? { ...a, volume: Number(e.target.value) }
                          : a
                      )
                    )
                  }
                  className="accent-emerald-500"
                />
              </label>
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <label className="flex flex-col gap-1">
                  <span className="text-zinc-400">Fade In ({selectedAudio.fadeInSecs.toFixed(1)}s)</span>
                  <input
                    type="range"
                    min={0}
                    max={5}
                    step={0.2}
                    value={selectedAudio.fadeInSecs}
                    onChange={(e) =>
                      setAudioTracks((prev) =>
                        prev.map((a) =>
                          a.id === selectedAudio.id
                            ? { ...a, fadeInSecs: Number(e.target.value) }
                            : a
                        )
                      )
                    }
                    className="accent-emerald-500"
                  />
                </label>
                <label className="flex flex-col gap-1">
                  <span className="text-zinc-400">Fade Out ({selectedAudio.fadeOutSecs.toFixed(1)}s)</span>
                  <input
                    type="range"
                    min={0}
                    max={5}
                    step={0.2}
                    value={selectedAudio.fadeOutSecs}
                    onChange={(e) =>
                      setAudioTracks((prev) =>
                        prev.map((a) =>
                          a.id === selectedAudio.id
                            ? { ...a, fadeOutSecs: Number(e.target.value) }
                            : a
                        )
                      )
                    }
                    className="accent-emerald-500"
                  />
                </label>
              </div>
              <label className="inline-flex items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1.5 text-[11px] text-emerald-200 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(selectedAudio.duckUnderVideo)}
                  onChange={(e) =>
                    setAudioTracks((prev) =>
                      prev.map((a) =>
                        a.id === selectedAudio.id
                          ? { ...a, duckUnderVideo: e.target.checked }
                          : a
                      )
                    )
                  }
                />
                Auto-Duck Music Under Speech
              </label>

              {/* 5-Band Voice Equalizer (Live Web Audio + 1:1 FFmpeg Export) */}
              <div className="space-y-2 border-t border-zinc-800 pt-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-semibold text-cyan-300 flex items-center gap-1.5">
                    <Sliders className="h-3.5 w-3.5" />
                    Voice Equalizer (5-Band EQ)
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      setAudioTracks((prev) =>
                        prev.map((a) =>
                          a.id === selectedAudio.id
                            ? { ...a, eqBands: [0, 0, 0, 0, 0] }
                            : a
                        )
                      )
                    }
                    className="text-[10px] text-zinc-400 hover:text-zinc-200 cursor-pointer"
                  >
                    Reset Flat
                  </button>
                </div>
                <div className="grid grid-cols-3 gap-1">
                  {VOICE_EQ_PRESETS.map((preset) => (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => {
                        pushHistory();
                        setAudioTracks((prev) =>
                          prev.map((a) =>
                            a.id === selectedAudio.id
                              ? { ...a, eqBands: [...preset.bands] as [number, number, number, number, number] }
                              : a
                          )
                        );
                      }}
                      className="rounded border border-zinc-700 bg-zinc-900 px-1.5 py-1 text-[10px] text-zinc-300 hover:border-cyan-400 hover:text-cyan-200 cursor-pointer"
                    >
                      {preset.label}
                    </button>
                  ))}
                </div>
                <div className="space-y-1.5">
                  {VOICE_EQ_BANDS.map((band, idx) => {
                    const val = selectedAudio.eqBands?.[idx] ?? 0;
                    return (
                      <label key={band.freq} className="flex items-center gap-2 text-[10px]">
                        <span className="w-16 shrink-0 text-zinc-400">
                          {band.label} <span className="text-zinc-500">({band.role})</span>
                        </span>
                        <input
                          type="range"
                          min={-12}
                          max={12}
                          step={0.5}
                          value={val}
                          onChange={(e) => {
                            const g = Number(e.target.value);
                            setAudioTracks((prev) =>
                              prev.map((a) => {
                                if (a.id !== selectedAudio.id) return a;
                                const next: [number, number, number, number, number] = [
                                  ...(a.eqBands ?? [0, 0, 0, 0, 0]),
                                ];
                                next[idx] = g;
                                return { ...a, eqBands: next };
                              })
                            );
                          }}
                          className="flex-1 accent-cyan-400"
                        />
                        <span className="w-10 text-right font-mono text-cyan-300">
                          {val > 0 ? `+${val.toFixed(1)}` : val.toFixed(1)}dB
                        </span>
                      </label>
                    );
                  })}
                </div>
              </div>
            </div>
          ) : selectedMediaOverlay ? (
            <div className="space-y-3">
              <div className="flex items-center justify-between">
                <h3 className="text-xs font-semibold text-cyan-400 flex items-center gap-1.5">
                  <Layers className="h-4 w-4" />
                  Track V2 Overlay Inspector
                </h3>
                <button
                  type="button"
                  onClick={() => {
                    pushHistory();
                    setMediaOverlays((prev) =>
                      prev.filter((m) => m.id !== selectedMediaOverlay.id)
                    );
                    setSelection(null);
                  }}
                  className="text-red-400 hover:text-red-300 cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
              <div className="truncate text-xs font-medium text-zinc-200">
                {selectedMediaOverlay.fileName || selectedMediaOverlay.path.split(/[\\/]/).pop()}
              </div>
              <div className="grid grid-cols-3 gap-1 text-[10px]">
                {[
                  { label: "Top-Left", x: 0.04, y: 0.05, scale: 28 },
                  { label: "Top-Right", x: 0.68, y: 0.05, scale: 28 },
                  { label: "Bot-Left", x: 0.04, y: 0.65, scale: 28 },
                  { label: "Bot-Right", x: 0.68, y: 0.65, scale: 28 },
                  { label: "Full B-Roll", x: 0, y: 0, scale: 100 },
                ].map((p) => (
                  <button
                    key={p.label}
                    type="button"
                    onClick={() =>
                      updateMediaOverlay(selectedMediaOverlay.id, {
                        x: p.x,
                        y: p.y,
                        scalePercent: p.scale,
                      })
                    }
                    className="rounded border border-zinc-700 bg-zinc-900 px-1.5 py-1 text-zinc-300 hover:border-cyan-400 hover:text-cyan-200 cursor-pointer"
                  >
                    {p.label}
                  </button>
                ))}
              </div>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Scale ({Math.round(selectedMediaOverlay.scalePercent)}%)
                </span>
                <input
                  type="range"
                  min={10}
                  max={100}
                  step={1}
                  value={selectedMediaOverlay.scalePercent}
                  onChange={(e) =>
                    updateMediaOverlay(selectedMediaOverlay.id, {
                      scalePercent: Number(e.target.value),
                    })
                  }
                  className="accent-cyan-500"
                />
              </label>
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <label className="flex flex-col gap-1">
                  <span className="text-zinc-400">
                    X ({Math.round(selectedMediaOverlay.x * 100)}%)
                  </span>
                  <input
                    type="range"
                    min={0}
                    max={0.92}
                    step={0.01}
                    value={selectedMediaOverlay.x}
                    onChange={(e) =>
                      updateMediaOverlay(selectedMediaOverlay.id, {
                        x: Number(e.target.value),
                      })
                    }
                    className="accent-cyan-500"
                  />
                </label>
                <label className="flex flex-col gap-1">
                  <span className="text-zinc-400">
                    Y ({Math.round(selectedMediaOverlay.y * 100)}%)
                  </span>
                  <input
                    type="range"
                    min={0}
                    max={0.92}
                    step={0.01}
                    value={selectedMediaOverlay.y}
                    onChange={(e) =>
                      updateMediaOverlay(selectedMediaOverlay.id, {
                        y: Number(e.target.value),
                      })
                    }
                    className="accent-cyan-500"
                  />
                </label>
              </div>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Opacity ({Math.round(selectedMediaOverlay.opacity * 100)}%)
                </span>
                <input
                  type="range"
                  min={0.1}
                  max={1}
                  step={0.05}
                  value={selectedMediaOverlay.opacity}
                  onChange={(e) =>
                    updateMediaOverlay(selectedMediaOverlay.id, {
                      opacity: Number(e.target.value),
                    })
                  }
                  className="accent-cyan-500"
                />
              </label>
              {selectedMediaOverlay.kind === "video" && (
                <label className="inline-flex items-center gap-2 text-[11px] text-zinc-300 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedMediaOverlay.muted}
                    onChange={(e) =>
                      updateMediaOverlay(selectedMediaOverlay.id, {
                        muted: e.target.checked,
                      })
                    }
                  />
                  Mute B-Roll Audio
                </label>
              )}
            </div>
          ) : selectedOverlay ? (
            <div className="space-y-3">
              <div className="flex items-center justify-between">
                <h3 className="text-xs font-semibold text-amber-400 flex items-center gap-1.5">
                  <Type className="h-4 w-4" />
                  Track T1 Title Inspector
                </h3>
                <button
                  type="button"
                  onClick={() => {
                    pushHistory();
                    setOverlays((prev) => prev.filter((o) => o.id !== selectedOverlay.id));
                    setSelection(null);
                  }}
                  className="text-red-400 hover:text-red-300 cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
              <input
                type="text"
                value={selectedOverlay.text}
                onChange={(e) => updateOverlay(selectedOverlay.id, { text: e.target.value })}
                placeholder="Caption or title text..."
                className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100"
              />
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">Placement</span>
                <select
                  value={selectedOverlay.position ?? "bottom"}
                  onChange={(e) =>
                    updateOverlay(selectedOverlay.id, {
                      position: e.target.value as OverlayPosition,
                    })
                  }
                  className="rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100"
                >
                  <option value="bottom">Bottom Caption</option>
                  <option value="top">Top Header</option>
                  <option value="center">Center Title</option>
                  <option value="lower_third">Lower Third Badge</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Font Size ({selectedOverlay.fontSize ?? 36}px)
                </span>
                <input
                  type="range"
                  min={16}
                  max={72}
                  step={2}
                  value={selectedOverlay.fontSize ?? 36}
                  onChange={(e) =>
                    updateOverlay(selectedOverlay.id, { fontSize: Number(e.target.value) })
                  }
                  className="accent-amber-500"
                />
              </label>
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <label className="flex items-center justify-between rounded-lg border border-zinc-800 bg-zinc-900 px-2 py-1">
                  <span className="text-zinc-400">Text</span>
                  <input
                    type="color"
                    value={selectedOverlay.colorHex ?? "#ffffff"}
                    onChange={(e) =>
                      updateOverlay(selectedOverlay.id, { colorHex: e.target.value })
                    }
                    className="h-5 w-7 cursor-pointer bg-transparent"
                  />
                </label>
                <label className="flex items-center justify-between rounded-lg border border-zinc-800 bg-zinc-900 px-2 py-1">
                  <span className="text-zinc-400">Pill BG</span>
                  <input
                    type="color"
                    value={selectedOverlay.bgHex ?? "#0f172a"}
                    onChange={(e) =>
                      updateOverlay(selectedOverlay.id, { bgHex: e.target.value })
                    }
                    className="h-5 w-7 cursor-pointer bg-transparent"
                  />
                </label>
              </div>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Opacity ({Math.round((selectedOverlay.opacity ?? 0.92) * 100)}%)
                </span>
                <input
                  type="range"
                  min={0.2}
                  max={1}
                  step={0.05}
                  value={selectedOverlay.opacity ?? 0.92}
                  onChange={(e) =>
                    updateOverlay(selectedOverlay.id, { opacity: Number(e.target.value) })
                  }
                  className="accent-amber-500"
                />
              </label>
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <label className="flex flex-col gap-1">
                  <span className="text-zinc-400">
                    Start ({selectedOverlay.startSecs.toFixed(1)}s)
                  </span>
                  <input
                    type="range"
                    min={0}
                    max={Math.max(10, layout.totalSecs)}
                    step={0.1}
                    value={selectedOverlay.startSecs}
                    onChange={(e) => {
                      const v = Number(e.target.value);
                      updateOverlay(selectedOverlay.id, {
                        startSecs: Math.min(v, selectedOverlay.endSecs - 0.3),
                      });
                    }}
                    className="accent-amber-500"
                  />
                </label>
                <label className="flex flex-col gap-1">
                  <span className="text-zinc-400">
                    End ({selectedOverlay.endSecs.toFixed(1)}s)
                  </span>
                  <input
                    type="range"
                    min={0.3}
                    max={Math.max(10, layout.totalSecs + 4)}
                    step={0.1}
                    value={selectedOverlay.endSecs}
                    onChange={(e) => {
                      const v = Number(e.target.value);
                      updateOverlay(selectedOverlay.id, {
                        endSecs: Math.max(v, selectedOverlay.startSecs + 0.3),
                      });
                    }}
                    className="accent-amber-500"
                  />
                </label>
              </div>
            </div>
          ) : selectedClip ? (
            <div className="space-y-3">
              <div className="flex items-center justify-between">
                <h3 className="text-xs font-semibold text-indigo-300 truncate">
                  {selectedClip.fileName || "Clip Inspector"}
                </h3>
                {(selectedClip.crop || selectedClip.kenBurnsStart) && (
                  <button
                    type="button"
                    onClick={() =>
                      updateClip(selectedClip.id, {
                        crop: null,
                        kenBurnsStart: null,
                        kenBurnsEnd: null,
                      })
                    }
                    className="text-[10px] text-amber-400 hover:underline cursor-pointer"
                  >
                    Reset Crop
                  </button>
                )}
              </div>

              {selectedClip.kind === "video" ? (
                <>
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="text-emerald-400">
                      Trim In ({selectedClip.inSecs.toFixed(2)}s)
                    </span>
                    <input
                      type="range"
                      min={0}
                      max={Math.max(0.5, (selectedClip.sourceDurationSecs ?? 5) - 0.1)}
                      step={0.1}
                      value={selectedClip.inSecs}
                      onChange={(e) => {
                        const val = Number(e.target.value);
                        updateClip(selectedClip.id, { inSecs: val });
                        if (videoRef.current) videoRef.current.currentTime = val;
                      }}
                      className="accent-emerald-500"
                    />
                  </label>
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="text-amber-400">
                      Trim Out ({(selectedClip.outSecs || selectedClip.sourceDurationSecs || 5).toFixed(2)}s)
                    </span>
                    <input
                      type="range"
                      min={0.1}
                      max={Math.max(0.5, selectedClip.sourceDurationSecs ?? 5)}
                      step={0.1}
                      value={selectedClip.outSecs || selectedClip.sourceDurationSecs || 5}
                      onChange={(e) => {
                        const val = Number(e.target.value);
                        updateClip(selectedClip.id, { outSecs: val });
                        if (videoRef.current) videoRef.current.currentTime = val;
                      }}
                      className="accent-amber-500"
                    />
                  </label>
                  <div className="grid grid-cols-2 gap-2 text-[11px]">
                    <label className="flex flex-col gap-1">
                      <span className="text-zinc-400">Speed ({selectedClip.speed.toFixed(2)}x)</span>
                      <input
                        type="range"
                        min={0.25}
                        max={3}
                        step={0.05}
                        value={selectedClip.speed}
                        onChange={(e) =>
                          updateClip(selectedClip.id, { speed: Number(e.target.value) })
                        }
                        className="accent-indigo-500"
                      />
                    </label>
                    <label className="flex flex-col gap-1">
                      <span className="text-zinc-400">
                        Volume ({Math.round(selectedClip.volume * 100)}%)
                      </span>
                      <input
                        type="range"
                        min={0}
                        max={2}
                        step={0.05}
                        value={selectedClip.volume}
                        onChange={(e) =>
                          updateClip(selectedClip.id, { volume: Number(e.target.value) })
                        }
                        className="accent-indigo-500"
                      />
                    </label>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => updateClip(selectedClip.id, { muted: !selectedClip.muted })}
                      className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] cursor-pointer ${
                        selectedClip.muted
                          ? "border-red-500/40 bg-red-500/15 text-red-300"
                          : "border-zinc-700 bg-zinc-800 text-zinc-200"
                      }`}
                    >
                      {selectedClip.muted ? (
                        <VolumeX className="h-3.5 w-3.5" />
                      ) : (
                        <Volume2 className="h-3.5 w-3.5" />
                      )}
                      {selectedClip.muted ? "Muted" : "Audio On"}
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleDetachAudioInline(selectedClip)}
                      className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] text-emerald-300 hover:bg-emerald-500/25 cursor-pointer"
                    >
                      <Music className="h-3.5 w-3.5" />
                      Detach Audio
                    </button>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() =>
                        updateClip(selectedClip.id, { reverse: !selectedClip.reverse })
                      }
                      className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] cursor-pointer ${
                        selectedClip.reverse
                          ? "border-amber-500/50 bg-amber-500/20 text-amber-300 font-semibold"
                          : "border-zinc-700 bg-zinc-800 text-zinc-300"
                      }`}
                    >
                      <Rewind className="h-3.5 w-3.5" />
                      {selectedClip.reverse ? "Reversed" : "Reverse Clip"}
                    </button>
                    <button
                      type="button"
                      onClick={handleDuplicateSelectedClip}
                      className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] text-zinc-300 hover:bg-zinc-700 cursor-pointer"
                    >
                      <Copy className="h-3.5 w-3.5" />
                      Duplicate
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="text-zinc-400">
                      Duration ({selectedClip.durationSecs.toFixed(1)}s)
                    </span>
                    <input
                      type="range"
                      min={1}
                      max={15}
                      step={0.5}
                      value={selectedClip.durationSecs}
                      onChange={(e) =>
                        updateClip(selectedClip.id, { durationSecs: Number(e.target.value) })
                      }
                      className="accent-indigo-500"
                    />
                  </label>
                  {selectedClip.kind === "image" && (
                    <label className="flex flex-col gap-1 text-[11px]">
                      <span className="text-zinc-400">Ken Burns Preset</span>
                      <select
                        value={selectedClip.kenBurns}
                        onChange={(e) =>
                          updateClip(selectedClip.id, {
                            kenBurns: e.target.value as KenBurnsPreset,
                          })
                        }
                        className="rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100"
                      >
                        <option value="none">Still</option>
                        <option value="zoom_in">Slow Zoom In</option>
                        <option value="zoom_out">Slow Zoom Out</option>
                        <option value="pan_left">Pan Left</option>
                        <option value="pan_right">Pan Right</option>
                      </select>
                    </label>
                  )}
                  {selectedClip.kind === "title_card" && (
                    <div className="space-y-2 text-[11px]">
                      <input
                        type="text"
                        value={selectedClip.titleText ?? ""}
                        onChange={(e) => updateClip(selectedClip.id, { titleText: e.target.value })}
                        placeholder="Main title..."
                        className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100"
                      />
                      <input
                        type="text"
                        value={selectedClip.subtitleText ?? ""}
                        onChange={(e) =>
                          updateClip(selectedClip.id, { subtitleText: e.target.value })
                        }
                        placeholder="Subtitle..."
                        className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100"
                      />
                    </div>
                  )}
                </>
              )}

              {selectedClip.kind !== "title_card" && (
                <div className="space-y-2 border-t border-zinc-800 pt-2.5 text-[11px]">
                  <div className="flex items-center justify-between">
                    <span className="font-semibold text-zinc-400">Transform</span>
                    <span className="text-[10px] text-zinc-500">{selectedClip.rotate}°</span>
                  </div>
                  <div className="grid grid-cols-3 gap-1.5">
                    <button
                      type="button"
                      onClick={() =>
                        updateClip(selectedClip.id, {
                          rotate: ((selectedClip.rotate || 0) + 90) % 360,
                        })
                      }
                      className="inline-flex items-center justify-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                    >
                      <RotateCw className="h-3 w-3" />
                      90°
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        updateClip(selectedClip.id, { flipH: !selectedClip.flipH })
                      }
                      className={`inline-flex items-center justify-center gap-1 rounded-lg border px-2 py-1 text-[10px] cursor-pointer ${
                        selectedClip.flipH
                          ? "border-indigo-400 bg-indigo-600/30 text-indigo-200"
                          : "border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                      }`}
                    >
                      <FlipHorizontal2 className="h-3 w-3" />
                      Flip H
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        updateClip(selectedClip.id, { flipV: !selectedClip.flipV })
                      }
                      className={`inline-flex items-center justify-center gap-1 rounded-lg border px-2 py-1 text-[10px] cursor-pointer ${
                        selectedClip.flipV
                          ? "border-indigo-400 bg-indigo-600/30 text-indigo-200"
                          : "border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                      }`}
                    >
                      <FlipVertical2 className="h-3 w-3" />
                      Flip V
                    </button>
                  </div>
                  <div className="font-semibold text-zinc-400 flex items-center gap-1 pt-1">
                    <Wand2 className="h-3.5 w-3.5 text-violet-400" />
                    Color & Look
                  </div>
                  <select
                    value={selectedClip.colorFilter}
                    onChange={(e) =>
                      updateClip(selectedClip.id, {
                        colorFilter: e.target.value as VideoColorFilter,
                      })
                    }
                    className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100"
                  >
                    <option value="none">Original</option>
                    <option value="cinematic">Cinematic</option>
                    <option value="vintage">Vintage</option>
                    <option value="vivid">Vivid</option>
                    <option value="warm">Warm</option>
                    <option value="cool">Cool</option>
                    <option value="bw_tonal">B&amp;W Tonal</option>
                    <option value="super8">Super 8</option>
                  </select>
                  <label className="flex flex-col gap-0.5">
                    <span className="text-zinc-400">
                      Brightness ({selectedClip.brightness.toFixed(2)})
                    </span>
                    <input
                      type="range"
                      min={-0.5}
                      max={0.5}
                      step={0.05}
                      value={selectedClip.brightness}
                      onChange={(e) =>
                        updateClip(selectedClip.id, { brightness: Number(e.target.value) })
                      }
                      className="accent-violet-500"
                    />
                  </label>
                  <label className="flex flex-col gap-0.5">
                    <span className="text-zinc-400">
                      Contrast ({selectedClip.contrast.toFixed(2)})
                    </span>
                    <input
                      type="range"
                      min={0.5}
                      max={1.8}
                      step={0.05}
                      value={selectedClip.contrast}
                      onChange={(e) =>
                        updateClip(selectedClip.id, { contrast: Number(e.target.value) })
                      }
                      className="accent-violet-500"
                    />
                  </label>
                  <label className="flex flex-col gap-0.5">
                    <span className="text-zinc-400">
                      Saturation ({selectedClip.saturation.toFixed(2)})
                    </span>
                    <input
                      type="range"
                      min={0}
                      max={2.2}
                      step={0.05}
                      value={selectedClip.saturation}
                      onChange={(e) =>
                        updateClip(selectedClip.id, { saturation: Number(e.target.value) })
                      }
                      className="accent-violet-500"
                    />
                  </label>
                  <label className="inline-flex items-center gap-1.5 text-zinc-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={selectedClip.vignette}
                      onChange={(e) =>
                        updateClip(selectedClip.id, { vignette: e.target.checked })
                      }
                    />
                    Cinema Vignette
                  </label>
                </div>
              )}
            </div>
          ) : (
            <div className="py-12 text-center text-xs text-zinc-500">
              Click any clip, transition ◇, or green audio waveform on the timeline to inspect & edit.
            </div>
          )}
        </div>
      </div>

      {/* Movable Horizontal Divider: Studio Workspace <-> Bottom Timeline */}
      <div
        onPointerDown={(e) => {
          e.preventDefault();
          dividerDragRef.current = {
            kind: "timeline",
            startPos: e.clientY,
            origSize: timelineHeight,
          };
        }}
        title="Drag up or down to resize Timeline height"
        className="h-1.5 shrink-0 cursor-row-resize bg-zinc-900 hover:bg-indigo-500/70 active:bg-indigo-400 transition-colors border-t border-zinc-800 flex items-center justify-center"
      >
        <div className="h-0.5 w-10 rounded-full bg-zinc-600" />
      </div>

      {/* Bottom Precision Multi-Track Timeline with Calibrated Time Bar & Draggable Playhead Cursor */}
      <div
        style={{ height: `${timelineHeight}px` }}
        className="shrink-0 bg-zinc-950 flex flex-col"
      >
        {/* Track Actions & Timeline Zoom Bar */}
        <div className="flex items-center justify-between border-b border-zinc-800 px-4 py-1.5 bg-zinc-900/70">
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void handleAddVideosOrPhotos()}
              className="inline-flex items-center gap-1 rounded-lg bg-indigo-600/20 border border-indigo-500/40 px-2.5 py-1 text-[11px] font-medium text-indigo-300 hover:bg-indigo-600/30 cursor-pointer"
            >
              <ImagePlus className="h-3.5 w-3.5" />
              + Add Videos / Photos
            </button>
            <button
              type="button"
              onClick={() => void handleAddMediaOverlay()}
              className="inline-flex items-center gap-1 rounded-lg border border-cyan-500/40 bg-cyan-500/15 px-2.5 py-1 text-[11px] font-medium text-cyan-300 hover:bg-cyan-500/25 cursor-pointer"
            >
              <Layers className="h-3.5 w-3.5" />
              + B-Roll / Logo
            </button>
            <button
              type="button"
              onClick={handleAddTitleCard}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
            >
              <Type className="h-3.5 w-3.5 text-sky-400" />
              + Title Card
            </button>
            <button
              type="button"
              onClick={() => void handleAddAudioFile()}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
            >
              <Music className="h-3.5 w-3.5 text-emerald-400" />
              + Add Music / Audio
            </button>
            <button
              type="button"
              onClick={() => setShowTtsVoiceover(true)}
              className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-2.5 py-1 text-[11px] font-medium text-indigo-300 hover:bg-indigo-500/25 cursor-pointer"
              title="Generate an offline Text-to-Speech voiceover directly onto Audio Line A2"
            >
              <Mic className="h-3.5 w-3.5" />
              + Voiceover (TTS)
            </button>
            <button
              type="button"
              onClick={() =>
                setAutoCaptionSources(collectSpeechSources(clips, transitions, audioTracks))
              }
              className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-2.5 py-1 text-[11px] font-medium text-indigo-300 hover:bg-indigo-500/25 cursor-pointer"
              title="Transcribe the speech on the timeline into captions on Track T1"
            >
              <Captions className="h-3.5 w-3.5" />
              Auto Captions
            </button>
            {clips.some((c) => c.kind === "video" && !c.muted) && (
              <button
                type="button"
                onClick={() => void handleExtractAllVideoAudios()}
                className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] font-medium text-emerald-300 hover:bg-emerald-500/25 cursor-pointer"
                title="Extract audio from all video clips directly onto the Audio Line"
              >
                <Music className="h-3.5 w-3.5" />
                Extract All Audio
              </button>
            )}
            {audioTracks.length >= 2 && (
              <button
                type="button"
                onClick={() => void handleCombineAudioTracks(selectedAudioIds.length >= 2)}
                className="inline-flex items-center gap-1 rounded-lg border border-cyan-500/40 bg-cyan-500/15 px-2.5 py-1 text-[11px] font-medium text-cyan-200 hover:bg-cyan-500/25 cursor-pointer"
                title="Mix & combine selected (or all) audio strips into one unified track on A1"
              >
                <Merge className="h-3.5 w-3.5" />
                {selectedAudioIds.length >= 2
                  ? `Combine Selected (${selectedAudioIds.length})`
                  : "Combine All Audio"}
              </button>
            )}
            <button
              type="button"
              onClick={() => setMinAudioLanes((n) => Math.min(8, n + 1))}
              className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-2 py-1 text-[11px] font-medium text-emerald-300 hover:bg-emerald-500/20 cursor-pointer"
              title="Add a new Audio Line (A3, A4...) for layering multiple audio tracks"
            >
              <Plus className="h-3.5 w-3.5" />
              Audio Line
            </button>
            <button
              type="button"
              onClick={handleAddStyledTitle}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5 text-amber-400" />
              + Caption / Lower Third
            </button>
          </div>

          <div className="flex items-center gap-2 text-[11px] text-zinc-400">
            <button
              type="button"
              onClick={() => setSnapEnabled((s) => !s)}
              className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] cursor-pointer ${
                snapEnabled
                  ? "border-indigo-400 bg-indigo-500/20 text-indigo-200"
                  : "border-zinc-700 bg-zinc-800 text-zinc-400"
              }`}
              title="Magnetic snapping to playhead and clip edges"
            >
              <Magnet className="h-3 w-3" />
              Snap
            </button>
            <ZoomIn className="h-3.5 w-3.5" />
            <input
              type="range"
              min={12}
              max={220}
              step={4}
              value={pxPerSec}
              onChange={(e) => setPxPerSec(Number(e.target.value))}
              className="w-24 accent-indigo-500"
              title="Zoom timeline scale (or Cmd/Ctrl + Scroll Wheel over timeline)"
            />
            <button
              type="button"
              onClick={() => {
                const containerW = (timelineScrollRef.current?.clientWidth ?? 900) - TRACK_HEADER_W - 40;
                if (projectTotalSecs > 0.5) {
                  setPxPerSec(Math.max(12, Math.min(220, Math.floor(containerW / (projectTotalSecs + 1)))));
                }
              }}
              className="inline-flex items-center gap-1 rounded border border-zinc-700 bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-300 hover:bg-zinc-700 cursor-pointer"
              title="Fit entire timeline into view"
            >
              <Maximize2 className="h-3 w-3" />
              Fit
            </button>
          </div>
        </div>

        {/* Scrollable Proportional Timeline Surface */}
        <div
          ref={timelineScrollRef}
          className="relative flex-1 overflow-x-auto overflow-y-auto select-none"
        >
          <div
            className="relative min-h-full"
            style={{ width: `${timelineContentW + TRACK_HEADER_W + 40}px` }}
          >
            {/* Calibrated Time Ruler Bar (Click or Drag to Scrub) */}
            <div className="sticky top-0 z-30 flex h-7 border-b border-zinc-800 bg-zinc-900/95">
              <div
                className="shrink-0 border-r border-zinc-800 flex items-center justify-center text-[9px] font-bold text-zinc-500"
                style={{ width: `${TRACK_HEADER_W}px` }}
              >
                TIME
              </div>
              <div
                ref={rulerRef}
                className="relative flex-1 cursor-ew-resize"
                onPointerDown={(e) => {
                  scrubbingRef.current = true;
                  handleRulerPointer(e.clientX);
                }}
                onPointerMove={(e) => {
                  const rect = e.currentTarget.getBoundingClientRect();
                  const t = pxToTime(Math.max(0, e.clientX - rect.left), pxPerSec);
                  setHoverTime(t);
                  if (scrubbingRef.current) {
                    seekToTimelineTime(t);
                  }
                }}
                onPointerLeave={() => setHoverTime(null)}
              >
                {rulerTicks.map((tk) => (
                  <div
                    key={tk.secs}
                    className="pointer-events-none absolute bottom-0"
                    style={{ left: `${timeToPx(tk.secs, pxPerSec)}px` }}
                  >
                    <div
                      className={`w-px ${
                        tk.major ? "h-3 bg-zinc-500" : "h-1.5 bg-zinc-700"
                      }`}
                    />
                    {tk.major && (
                      <span className="absolute -top-3.5 left-1 whitespace-nowrap font-mono text-[9px] text-zinc-400">
                        {formatTimecode(tk.secs).slice(0, 5)}
                      </span>
                    )}
                  </div>
                ))}
                {hoverTime !== null && (
                  <div
                    className="pointer-events-none absolute top-0.5 rounded bg-zinc-800/90 px-1 py-0.5 font-mono text-[9px] text-zinc-200 border border-zinc-700"
                    style={{ left: `${timeToPx(hoverTime, pxPerSec) + 4}px` }}
                  >
                    {formatTimecode(hoverTime)}
                  </div>
                )}
              </div>
            </div>

            {/* Full-Height Hover Skimmer Line */}
            {hoverTime !== null && (
              <div
                className="pointer-events-none absolute top-7 bottom-0 z-20 w-px bg-zinc-400/40"
                style={{ left: `${TRACK_HEADER_W + timeToPx(hoverTime, pxPerSec)}px` }}
              />
            )}

            {/* Full-Height Draggable Red Playhead Cursor Line + Floating Timecode Pill */}
            <div
              className="pointer-events-none absolute top-0 bottom-0 z-30"
              style={{ left: `${TRACK_HEADER_W + timeToPx(timelinePlayhead, pxPerSec)}px` }}
            >
              <div
                onPointerDown={(e) => {
                  e.stopPropagation();
                  scrubbingRef.current = true;
                  handleRulerPointer(e.clientX);
                }}
                title="Drag playhead left or right to scrub"
                className="pointer-events-auto relative -translate-x-1/2 flex flex-col items-center cursor-ew-resize"
              >
                <div className="rounded bg-rose-600 px-1.5 py-0.5 font-mono text-[9px] font-bold text-white shadow-md whitespace-nowrap hover:bg-rose-500">
                  {formatTimecode(timelinePlayhead)}
                </div>
                <div className="h-0 w-0 border-x-4 border-t-4 border-x-transparent border-t-rose-600" />
              </div>
              <div className="absolute top-6 bottom-0 left-0 w-0.5 -translate-x-1/2 bg-rose-500 shadow-[0_0_6px_rgba(244,63,94,0.8)]" />
            </div>

            {/* Track V2: Picture-in-Picture, B-Roll Video & Logo Overlays */}
            {mediaOverlays.length > 0 && (
              <div className="flex h-10 border-b border-zinc-800/80 bg-zinc-950/50">
                <div
                  className="shrink-0 border-r border-zinc-800 flex items-center justify-center text-[10px] font-bold text-cyan-400"
                  style={{ width: `${TRACK_HEADER_W}px` }}
                >
                  V2
                </div>
                <div className="relative flex-1">
                  {mediaOverlays.map((mo) => {
                    const leftPx = timeToPx(mo.startSecs, pxPerSec);
                    const widthPx = Math.max(
                      48,
                      timeToPx(Math.max(0.3, mo.endSecs - mo.startSecs), pxPerSec)
                    );
                    const isSel =
                      selection?.type === "media_overlay" && selection.id === mo.id;
                    return (
                      <div
                        key={mo.id}
                        onClick={(e) => {
                          setSelection({ type: "media_overlay", id: mo.id });
                          seekToTimelineTime(clientXToTimelineTime(e.clientX));
                        }}
                        onContextMenu={(e) =>
                          openTimelineContextMenu(e, { type: "media_overlay", id: mo.id })
                        }
                        onPointerDown={(e) => {
                          if (e.button !== 0) return;
                          pushHistory();
                          dragOpRef.current = {
                            kind: "media_overlay_move",
                            id: mo.id,
                            startX: e.clientX,
                            origStart: mo.startSecs,
                            origEnd: mo.endSecs,
                          };
                        }}
                        style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                        className={`absolute top-1 bottom-1 flex items-center justify-between gap-1 rounded-md border px-2 text-[10px] cursor-grab active:cursor-grabbing ${
                          isSel
                            ? "border-cyan-300 bg-cyan-950/80 text-cyan-100 ring-1 ring-cyan-400 z-10"
                            : "border-cyan-500/40 bg-cyan-950/45 text-cyan-200 hover:border-cyan-400"
                        }`}
                      >
                        <div
                          onPointerDown={(e) => {
                            e.stopPropagation();
                            pushHistory();
                            dragOpRef.current = {
                              kind: "media_overlay_left",
                              id: mo.id,
                              startX: e.clientX,
                              origStart: mo.startSecs,
                              origEnd: mo.endSecs,
                            };
                          }}
                          className="absolute inset-y-0 left-0 w-2 cursor-ew-resize hover:bg-cyan-400/70"
                        />
                        <div
                          onPointerDown={(e) => {
                            e.stopPropagation();
                            pushHistory();
                            dragOpRef.current = {
                              kind: "media_overlay_right",
                              id: mo.id,
                              startX: e.clientX,
                              origStart: mo.startSecs,
                              origEnd: mo.endSecs,
                            };
                          }}
                          className="absolute inset-y-0 right-0 w-2 cursor-ew-resize hover:bg-cyan-400/70"
                        />
                        <span className="truncate pointer-events-none">
                          {mo.fileName || "Overlay"} ({Math.round(mo.scalePercent)}%)
                        </span>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}

            {/* Track V1: Proportional Continuous Small-Video Filmstrips + Direct-Drag Trim Handles */}
            <div
              onDragOver={(e) => {
                if (draggingBinAssetId) {
                  e.preventDefault();
                  setDropTargetLane("v1");
                  setDropTargetTime(clientXToTimelineTime(e.clientX));
                }
              }}
              onDragLeave={() => {
                setDropTargetLane((cur) => (cur === "v1" ? null : cur));
              }}
              onDrop={(e) => {
                const binId = e.dataTransfer.getData("text/wandel-bin-id") || draggingBinAssetId;
                setDropTargetLane(null);
                setDropTargetTime(null);
                if (!binId) return;
                const asset = mediaBin.find((m) => m.id === binId);
                if (asset && asset.kind !== "audio") {
                  e.preventDefault();
                  void addBinAssetToTimeline(asset, "v1");
                }
                setDraggingBinAssetId(null);
              }}
              className={`flex h-20 border-b border-zinc-800/80 transition-colors ${
                dropTargetLane === "v1"
                  ? "bg-indigo-500/15 ring-1 ring-inset ring-indigo-400/70"
                  : "bg-zinc-950/60"
              }`}
            >
              <div
                className="shrink-0 border-r border-zinc-800 flex items-center justify-center text-[10px] font-bold text-indigo-400"
                style={{ width: `${TRACK_HEADER_W}px` }}
              >
                V1
              </div>
              <div className="relative flex-1">
                {clips.map((c, idx) => {
                  const itemLayout = layout.items[idx];
                  if (!itemLayout) return null;
                  const leftPx = timeToPx(itemLayout.startSecs, pxPerSec);
                  const widthPx = Math.max(48, timeToPx(itemLayout.durationSecs, pxPerSec));
                  const isSel = selection?.type === "clip" && selection.id === c.id;
                  const tr = idx < transitions.length ? transitions[idx] : null;
                  const trSelected =
                    selection?.type === "transition" && selection.index === idx;

                  return (
                    <div key={c.id}>
                      <div
                        draggable
                        onDragStart={(e) => {
                          e.dataTransfer.effectAllowed = "move";
                          setDragReorderClipIdx(idx);
                        }}
                        onDragOver={(e) => {
                          if (dragReorderClipIdx !== null && dragReorderClipIdx !== idx) {
                            e.preventDefault();
                          }
                        }}
                        onDrop={(e) => {
                          e.preventDefault();
                          if (dragReorderClipIdx !== null && dragReorderClipIdx !== idx) {
                            pushHistory();
                            const res = reorderClipsWithTransitions(
                              clips,
                              transitions,
                              dragReorderClipIdx,
                              idx
                            );
                            setClips(res.clips);
                            setTransitions(res.transitions);
                            setActiveClipIdx(idx);
                            setNotice("Reordered clips on Video Line (V1)");
                          }
                          setDragReorderClipIdx(null);
                        }}
                        onDragEnd={() => setDragReorderClipIdx(null)}
                        onClick={(e) => {
                          if (didDragRef.current) {
                            didDragRef.current = false;
                            return;
                          }
                          setSelection({ type: "clip", id: c.id });
                          seekToTimelineTime(clientXToTimelineTime(e.clientX));
                        }}
                        onContextMenu={(e) =>
                          openTimelineContextMenu(e, { type: "clip", id: c.id })
                        }
                        style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                        className={`group absolute top-1.5 bottom-1.5 rounded-lg border overflow-hidden cursor-pointer ${
                          isSel
                            ? "border-indigo-400 ring-2 ring-indigo-500/50 z-10"
                            : "border-zinc-700 hover:border-zinc-500"
                        } bg-zinc-900`}
                      >
                        {/* Continuous Small-Video Filmstrip Background */}
                        {c.filmstripUrl ? (
                          <div
                            className="absolute inset-0 opacity-75"
                            style={{
                              backgroundImage: `url(${c.filmstripUrl})`,
                              backgroundSize: "auto 100%",
                              backgroundRepeat: "repeat-x",
                            }}
                          />
                        ) : null}

                        {/* Left Direct-Drag Trim Handle */}
                        {c.kind === "video" && (
                          <div
                            onPointerDown={(e) => {
                              e.stopPropagation();
                              pushHistory();
                              dragOpRef.current = {
                                kind: "clip_left",
                                id: c.id,
                                startX: e.clientX,
                                origIn: c.inSecs || 0,
                                origOut: c.outSecs || c.sourceDurationSecs || 5,
                                srcDur: c.sourceDurationSecs || 5,
                              };
                            }}
                            title="Drag to trim clip start"
                            className="absolute inset-y-0 left-0 z-20 w-2 cursor-ew-resize bg-emerald-500/0 hover:bg-emerald-500/80 transition-colors"
                          />
                        )}

                        {/* Right Direct-Drag Trim Handle */}
                        <div
                          onPointerDown={(e) => {
                            e.stopPropagation();
                            pushHistory();
                            dragOpRef.current = {
                              kind: "clip_right",
                              id: c.id,
                              startX: e.clientX,
                              origIn: c.inSecs || 0,
                              origOut: c.outSecs || c.sourceDurationSecs || 5,
                              srcDur: c.sourceDurationSecs || 5,
                              isStill: c.kind !== "video",
                              origDur: c.durationSecs || 3.5,
                            };
                          }}
                          title="Drag to trim clip end"
                          className="absolute inset-y-0 right-0 z-20 w-2 cursor-ew-resize bg-amber-500/0 hover:bg-amber-500/80 transition-colors"
                        />

                        {/* Clip Label & Mini Actions */}
                        <div className="relative z-10 flex h-full flex-col justify-between p-1.5 bg-gradient-to-t from-black/80 via-black/10 to-black/60 pointer-events-none">
                          <div className="flex items-center justify-between gap-1">
                            <span className="truncate text-[10px] font-semibold text-white drop-shadow">
                              {c.kind === "title_card" ? c.titleText || "Title" : c.fileName || "Clip"}
                            </span>
                            <div className="pointer-events-auto flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition">
                              {c.kind === "video" && (
                                <button
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    void handleDetachAudioInline(c);
                                  }}
                                  title="Extract audio directly onto timeline audio track"
                                  className="rounded bg-emerald-600/90 p-0.5 text-white hover:bg-emerald-500 cursor-pointer"
                                >
                                  <Music className="h-3 w-3" />
                                </button>
                              )}
                              {idx > 0 && (
                                <button
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    moveClip(idx, -1);
                                  }}
                                  className="rounded bg-black/75 p-0.5 text-zinc-300 hover:text-white"
                                >
                                  <ArrowLeft className="h-3 w-3" />
                                </button>
                              )}
                              {idx + 1 < clips.length && (
                                <button
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    moveClip(idx, 1);
                                  }}
                                  className="rounded bg-black/75 p-0.5 text-zinc-300 hover:text-white"
                                >
                                  <ArrowRight className="h-3 w-3" />
                                </button>
                              )}
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  removeClip(idx);
                                }}
                                className="rounded bg-black/75 p-0.5 text-red-400 hover:text-red-300"
                              >
                                <Trash2 className="h-3 w-3" />
                              </button>
                            </div>
                          </div>
                          <div className="flex items-center justify-between text-[9px] text-zinc-200">
                            <span>{itemLayout.durationSecs.toFixed(1)}s</span>
                            <div className="flex items-center gap-1">
                              {c.reverse && (
                                <span className="rounded bg-amber-500/80 px-1 text-[8px] font-bold text-zinc-950">
                                  REV
                                </span>
                              )}
                              {(c.crop || c.kenBurnsStart) && (
                                <span className="rounded bg-indigo-500/70 px-1 text-[8px] font-bold">
                                  CROP
                                </span>
                              )}
                              {c.muted && <VolumeX className="h-3 w-3 text-red-400" />}
                            </div>
                          </div>
                        </div>
                      </div>

                      {/* Transition Diamond Seam Button */}
                      {tr && (
                        <button
                          type="button"
                          onClick={() => setSelection({ type: "transition", index: idx })}
                          style={{ left: `${leftPx + widthPx - 14}px` }}
                          title={`Transition: ${tr.kind} (${tr.durationSecs.toFixed(2)}s)`}
                          className={`absolute top-1/2 -translate-y-1/2 z-20 flex h-7 w-7 items-center justify-center rounded-full border text-[10px] font-bold shadow-md transition cursor-pointer ${
                            trSelected
                              ? "border-violet-300 bg-violet-600 text-white scale-110"
                              : tr.kind === "none"
                              ? "border-zinc-700 bg-zinc-900 text-zinc-500 hover:border-zinc-500"
                              : "border-violet-400/70 bg-violet-950/90 text-violet-200 hover:bg-violet-800"
                          }`}
                        >
                          ◇
                        </button>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>

            {/* Dedicated Extracted Audio Line (A1*) + Explicit Multi-Lane Audio Lines (A2, A3...) */}
            {Array.from({ length: explicitAudioLaneCount }, (_, laneIdx) => {
              const laneTracks = audioTracks.filter(
                (at) => resolveAudioTrackLane(at) === laneIdx
              );
              const laneMuted = mutedAudioLanes.has(laneIdx);
              return (
                <div
                  key={`audio-lane-${laneIdx}`}
                  onDragOver={(e) => {
                    if (draggingBinAssetId) {
                      e.preventDefault();
                      setDropTargetLane(laneIdx);
                      setDropTargetTime(clientXToTimelineTime(e.clientX));
                    }
                  }}
                  onDragLeave={() => {
                    setDropTargetLane((cur) => (cur === laneIdx ? null : cur));
                  }}
                  onDrop={(e) => {
                    const binId =
                      e.dataTransfer.getData("text/wandel-bin-id") || draggingBinAssetId;
                    setDropTargetLane(null);
                    setDropTargetTime(null);
                    if (!binId) return;
                    const asset = mediaBin.find((m) => m.id === binId);
                    if (asset && asset.kind === "audio") {
                      e.preventDefault();
                      const dropT = clientXToTimelineTime(e.clientX);
                      void addBinAssetToTimeline(asset, laneIdx, dropT);
                    }
                    setDraggingBinAssetId(null);
                  }}
                  className={`flex h-16 border-b border-zinc-800/80 transition-colors ${
                    dropTargetLane === laneIdx
                      ? "bg-emerald-500/15 ring-1 ring-inset ring-emerald-400/70"
                      : "bg-zinc-950/40"
                  }`}
                >
                  <div
                    className={`shrink-0 border-r border-zinc-800 flex flex-col items-center justify-center gap-0.5 text-[9px] font-bold ${
                      laneIdx === 0 ? "text-cyan-400" : "text-emerald-400"
                    }`}
                    style={{ width: `${TRACK_HEADER_W}px` }}
                    title={
                      laneIdx === 0
                        ? "Dedicated Extracted Video Audio Line (A1)"
                        : `Audio Line A${laneIdx + 1} (Drop audio here or drag strips between lines)`
                    }
                  >
                    <span>{laneIdx === 0 ? "A1*" : `A${laneIdx + 1}`}</span>
                    <button
                      type="button"
                      onClick={() =>
                        setMutedAudioLanes((prev) => {
                          const next = new Set(prev);
                          if (next.has(laneIdx)) next.delete(laneIdx);
                          else next.add(laneIdx);
                          return next;
                        })
                      }
                      title={`Mute / Unmute entire Lane A${laneIdx + 1}`}
                      className={`rounded px-1 text-[8px] cursor-pointer ${
                        laneMuted
                          ? "bg-red-500 text-white"
                          : "bg-zinc-800 text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      M
                    </button>
                  </div>
                  <div className="relative flex-1">
                    {dropTargetLane === laneIdx && dropTargetTime !== null && (
                      <div
                        className="pointer-events-none absolute inset-y-0 z-30 w-0.5 bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.9)]"
                        style={{ left: `${timeToPx(dropTargetTime, pxPerSec)}px` }}
                      >
                        <span className="absolute top-0.5 left-1 rounded bg-emerald-500 px-1 py-0.5 font-mono text-[8px] font-bold text-zinc-950 whitespace-nowrap">
                          {formatTimecode(dropTargetTime)}
                        </span>
                      </div>
                    )}
                    {laneTracks.length === 0 && (
                      <div className="pointer-events-none absolute inset-0 flex items-center pl-3 text-[10px] text-zinc-600">
                        {laneIdx === 0
                          ? "Extracted video audio appears here (press D on any video clip)"
                          : "Drop audio from Media Grid or drag strips onto this line"}
                      </div>
                    )}
                    {laneTracks.map((at) => {
                      const clipLen = effectiveAudioDuration(at);
                      const leftPx = timeToPx(at.startAtSecs, pxPerSec);
                      const widthPx = Math.max(54, timeToPx(clipLen, pxPerSec));
                      const isSel =
                        (selection?.type === "audio" && selection.id === at.id) ||
                        selectedAudioIds.includes(at.id);
                      const isSolo = soloAudioId === at.id;
                      const isMuted =
                        Boolean(at.muted) || laneMuted || (soloAudioId !== null && !isSolo);
                      const peaks =
                        at.peaks && at.peaks.length > 0 ? at.peaks : Array(48).fill(0.35);
                      const fadeInPx = Math.min(
                        widthPx * 0.45,
                        timeToPx(Math.max(0, at.fadeInSecs), pxPerSec)
                      );
                      const fadeOutPx = Math.min(
                        widthPx * 0.45,
                        timeToPx(Math.max(0, at.fadeOutSecs), pxPerSec)
                      );
                      const volTopPct = Math.max(
                        12,
                        Math.min(88, 100 - (Math.min(2, Math.max(0, at.volume)) / 2) * 80 - 10)
                      );
                      const playProgress =
                        clipLen > 0
                          ? (timelinePlayhead - at.startAtSecs) / clipLen
                          : -1;

                      return (
                        <div
                          key={at.id}
                          onClick={(e) => {
                            if (didDragRef.current) {
                              didDragRef.current = false;
                              return;
                            }
                            if (e.shiftKey || e.metaKey || e.ctrlKey) {
                              setSelectedAudioIds((prev) =>
                                prev.includes(at.id)
                                  ? prev.filter((id) => id !== at.id)
                                  : [...prev, at.id]
                              );
                            } else {
                              setSelectedAudioIds([at.id]);
                            }
                            setSelection({ type: "audio", id: at.id });
                            seekToTimelineTime(clientXToTimelineTime(e.clientX));
                          }}
                          onContextMenu={(e) =>
                            openTimelineContextMenu(e, { type: "audio", id: at.id })
                          }
                          onPointerDown={(e) => {
                            if (e.button !== 0) return;
                            didDragRef.current = false;
                            pushHistory();
                            dragOpRef.current = {
                              kind: "audio_move",
                              id: at.id,
                              startX: e.clientX,
                              startY: e.clientY,
                              origStart: at.startAtSecs,
                              origLane: laneIdx,
                            };
                          }}
                          style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                          className={`group absolute top-1 bottom-1 rounded-lg border overflow-hidden cursor-grab active:cursor-grabbing ${
                            isMuted ? "opacity-45" : "opacity-100"
                          } ${
                            isSel
                              ? "border-emerald-300 bg-emerald-950/85 ring-2 ring-emerald-500/45 z-10"
                              : "border-emerald-500/40 bg-emerald-950/55 hover:border-emerald-400/70"
                          }`}
                        >
                          {/* Symmetric Center-Line Voice Equalizer Bars */}
                          <div className="pointer-events-none absolute inset-x-1 top-4 bottom-1 flex items-center gap-[1px]">
                            {peaks.map((p, i) => {
                              const frac = i / Math.max(1, peaks.length);
                              const played = playProgress >= 0 && frac <= playProgress;
                              const barColor =
                                p > 0.78
                                  ? "bg-amber-400"
                                  : played
                                  ? "bg-cyan-300"
                                  : "bg-emerald-400/85";
                              return (
                                <div
                                  key={i}
                                  className={`flex-1 rounded-full ${barColor}`}
                                  style={{
                                    height: `${Math.max(14, Math.round(p * 100))}%`,
                                  }}
                                />
                              );
                            })}
                          </div>

                          {/* Visual Fade-In & Fade-Out Ramp Overlays */}
                          {fadeInPx > 2 && (
                            <svg
                              className="pointer-events-none absolute inset-y-0 left-0 z-10"
                              width={fadeInPx}
                              height="100%"
                              preserveAspectRatio="none"
                              viewBox="0 0 100 100"
                            >
                              <polygon
                                points="0,0 100,0 0,100"
                                fill="rgba(9,9,11,0.58)"
                              />
                              <line
                                x1="0"
                                y1="100"
                                x2="100"
                                y2="0"
                                stroke="#34d399"
                                strokeWidth="3"
                              />
                            </svg>
                          )}
                          {fadeOutPx > 2 && (
                            <svg
                              className="pointer-events-none absolute inset-y-0 right-0 z-10"
                              width={fadeOutPx}
                              height="100%"
                              preserveAspectRatio="none"
                              viewBox="0 0 100 100"
                            >
                              <polygon
                                points="0,0 100,0 100,100"
                                fill="rgba(9,9,11,0.58)"
                              />
                              <line
                                x1="0"
                                y1="0"
                                x2="100"
                                y2="100"
                                stroke="#fbbf24"
                                strokeWidth="3"
                              />
                            </svg>
                          )}

                          {/* Draggable Horizontal Volume Envelope Line */}
                          <div
                            onPointerDown={(e) => {
                              e.stopPropagation();
                              didDragRef.current = false;
                              pushHistory();
                              dragOpRef.current = {
                                kind: "audio_vol",
                                id: at.id,
                                startY: e.clientY,
                                origVol: at.volume,
                              };
                            }}
                            style={{ top: `${volTopPct}%` }}
                            title={`Drag up/down to adjust volume (${Math.round(at.volume * 100)}%)`}
                            className="absolute inset-x-2 z-20 h-1.5 -translate-y-1/2 cursor-ns-resize group/vol flex items-center"
                          >
                            <div className="h-[1.5px] w-full bg-white/50 group-hover/vol:bg-cyan-300 group-hover/vol:h-[2px]" />
                          </div>

                          {/* Draggable Fade-In Handle (Top-Left) */}
                          <div
                            onPointerDown={(e) => {
                              e.stopPropagation();
                              didDragRef.current = false;
                              pushHistory();
                              dragOpRef.current = {
                                kind: "audio_fade_in",
                                id: at.id,
                                startX: e.clientX,
                                origFade: at.fadeInSecs,
                                clipLen,
                              };
                            }}
                            style={{ left: `${Math.max(4, fadeInPx - 4)}px` }}
                            title={`Drag right for Fade In (${at.fadeInSecs.toFixed(1)}s)`}
                            className="absolute top-3.5 z-30 h-2.5 w-2.5 rounded-full border border-emerald-200 bg-emerald-500 shadow cursor-ew-resize hover:scale-125 transition"
                          />

                          {/* Draggable Fade-Out Handle (Top-Right) */}
                          <div
                            onPointerDown={(e) => {
                              e.stopPropagation();
                              didDragRef.current = false;
                              pushHistory();
                              dragOpRef.current = {
                                kind: "audio_fade_out",
                                id: at.id,
                                startX: e.clientX,
                                origFade: at.fadeOutSecs,
                                clipLen,
                              };
                            }}
                            style={{ right: `${Math.max(4, fadeOutPx - 4)}px` }}
                            title={`Drag left for Fade Out (${at.fadeOutSecs.toFixed(1)}s)`}
                            className="absolute top-3.5 z-30 h-2.5 w-2.5 rounded-full border border-amber-200 bg-amber-400 shadow cursor-ew-resize hover:scale-125 transition"
                          />

                          {/* Left Direct-Drag Audio Trim Handle */}
                          <div
                            onPointerDown={(e) => {
                              e.stopPropagation();
                              didDragRef.current = false;
                              pushHistory();
                              dragOpRef.current = {
                                kind: "audio_left",
                                id: at.id,
                                startX: e.clientX,
                                origIn: at.trimInSecs,
                                origOut: at.trimOutSecs || at.sourceDurationSecs || 30,
                                origStart: at.startAtSecs,
                                srcDur: at.sourceDurationSecs || 30,
                              };
                            }}
                            title="Drag to trim audio start"
                            className="absolute inset-y-0 left-0 z-20 w-2 cursor-ew-resize bg-emerald-300/0 hover:bg-emerald-300/80"
                          />

                          {/* Right Direct-Drag Audio Trim Handle */}
                          <div
                            onPointerDown={(e) => {
                              e.stopPropagation();
                              didDragRef.current = false;
                              pushHistory();
                              dragOpRef.current = {
                                kind: "audio_right",
                                id: at.id,
                                startX: e.clientX,
                                origIn: at.trimInSecs,
                                origOut: at.trimOutSecs || at.sourceDurationSecs || 30,
                                srcDur: at.sourceDurationSecs || 30,
                              };
                            }}
                            title="Drag to trim audio end"
                            className="absolute inset-y-0 right-0 z-20 w-2 cursor-ew-resize bg-amber-400/0 hover:bg-amber-400/80"
                          />

                          <div className="relative z-20 flex items-center justify-between gap-1 px-2 pt-0.5 text-[9px] font-semibold text-emerald-100 pointer-events-none">
                            <span className="truncate">{at.label}</span>
                            <div className="pointer-events-auto ml-1 flex items-center gap-1 shrink-0">
                              <button
                                type="button"
                                onPointerDown={(e) => e.stopPropagation()}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setAudioTracks((prev) =>
                                    prev.map((a) =>
                                      a.id === at.id ? { ...a, muted: !a.muted } : a
                                    )
                                  );
                                }}
                                title="Mute / Unmute audio strip"
                                className={`rounded px-1 text-[8px] font-bold cursor-pointer ${
                                  at.muted
                                    ? "bg-red-500 text-white"
                                    : "bg-black/50 text-zinc-300 hover:bg-zinc-700"
                                }`}
                              >
                                M
                              </button>
                              <button
                                type="button"
                                onPointerDown={(e) => e.stopPropagation()}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setSoloAudioId((cur) => (cur === at.id ? null : at.id));
                                }}
                                title="Solo this audio strip"
                                className={`rounded px-1 text-[8px] font-bold cursor-pointer ${
                                  isSolo
                                    ? "bg-amber-400 text-zinc-950"
                                    : "bg-black/50 text-zinc-300 hover:bg-zinc-700"
                                }`}
                              >
                                S
                              </button>
                              {at.duckUnderVideo && (
                                <span className="rounded bg-emerald-400/80 px-1 text-[8px] font-bold text-zinc-950">
                                  DUCK
                                </span>
                              )}
                              <span className="opacity-80">{clipLen.toFixed(1)}s</span>
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}

            {/* Track T1: Styled Timed Text / Caption Overlays (Direct-Drag Move & Trim) */}
            <div className="flex h-10 bg-zinc-950/30">
              <div
                className="shrink-0 border-r border-zinc-800 flex items-center justify-center text-[10px] font-bold text-amber-400"
                style={{ width: `${TRACK_HEADER_W}px` }}
              >
                T1
              </div>
              <div className="relative flex-1">
                {overlays.map((ov) => {
                  const leftPx = timeToPx(ov.startSecs, pxPerSec);
                  const widthPx = Math.max(
                    54,
                    timeToPx(Math.max(0.3, ov.endSecs - ov.startSecs), pxPerSec)
                  );
                  const isSel = selection?.type === "overlay" && selection.id === ov.id;
                  return (
                    <div
                      key={ov.id}
                      onClick={(e) => {
                        setSelection({ type: "overlay", id: ov.id });
                        seekToTimelineTime(clientXToTimelineTime(e.clientX));
                      }}
                      onContextMenu={(e) =>
                        openTimelineContextMenu(e, { type: "overlay", id: ov.id })
                      }
                      onPointerDown={(e) => {
                        if (e.button !== 0) return;
                        pushHistory();
                        dragOpRef.current = {
                          kind: "overlay_move",
                          id: ov.id,
                          startX: e.clientX,
                          origStart: ov.startSecs,
                          origEnd: ov.endSecs,
                        };
                      }}
                      style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                      className={`absolute top-1 bottom-1 flex items-center justify-between gap-1 rounded-md border px-2 text-[10px] cursor-grab active:cursor-grabbing ${
                        isSel
                          ? "border-amber-300 bg-amber-500/30 text-amber-100 ring-1 ring-amber-400 z-10"
                          : "border-amber-500/40 bg-amber-500/15 text-amber-200 hover:border-amber-400"
                      }`}
                    >
                      <div
                        onPointerDown={(e) => {
                          e.stopPropagation();
                          pushHistory();
                          dragOpRef.current = {
                            kind: "overlay_left",
                            id: ov.id,
                            startX: e.clientX,
                            origStart: ov.startSecs,
                            origEnd: ov.endSecs,
                          };
                        }}
                        className="absolute inset-y-0 left-0 w-2 cursor-ew-resize hover:bg-amber-400/70"
                      />
                      <div
                        onPointerDown={(e) => {
                          e.stopPropagation();
                          pushHistory();
                          dragOpRef.current = {
                            kind: "overlay_right",
                            id: ov.id,
                            startX: e.clientX,
                            origStart: ov.startSecs,
                            origEnd: ov.endSecs,
                          };
                        }}
                        className="absolute inset-y-0 right-0 w-2 cursor-ew-resize hover:bg-amber-400/70"
                      />
                      <span className="truncate pointer-events-none">{ov.text}</span>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* Floating Live Audio Drag Position Badge */}
      {audioDragBadge && (
        <div
          style={{ left: `${audioDragBadge.x + 14}px`, top: `${audioDragBadge.y - 26}px` }}
          className="pointer-events-none fixed z-50 rounded-md border border-emerald-400/60 bg-zinc-900/95 px-2 py-0.5 font-mono text-[10px] font-semibold text-emerald-300 shadow-xl"
        >
          {audioDragBadge.text}
        </div>
      )}

      {/* Right-Click Timeline Context Menu (Split at Cursor, Trim Start/End, Detach Audio, Freeze, Duplicate, Delete) */}
      {contextMenu && (
        <div
          onPointerDown={(e) => e.stopPropagation()}
          style={{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }}
          className="fixed z-50 w-56 rounded-xl border border-zinc-700 bg-zinc-900/95 p-1.5 text-xs text-zinc-100 shadow-2xl backdrop-blur-md"
        >
          <div className="mb-1 flex items-center justify-between border-b border-zinc-800 px-2 py-1 text-[10px] font-mono text-zinc-400">
            <span>Timeline Cursor</span>
            <span className="text-rose-400 font-semibold">
              {formatTimecode(contextMenu.timeSecs)}
            </span>
          </div>

          {(contextMenu.target?.type === "clip" || contextMenu.target?.type === "audio") && (
            <button
              type="button"
              onClick={() => {
                splitAtTimelineTime(contextMenu.timeSecs, contextMenu.target);
                setContextMenu(null);
              }}
              className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left hover:bg-indigo-600/30 cursor-pointer"
            >
              <span className="flex items-center gap-2">
                <Scissors className="h-3.5 w-3.5 text-amber-400" />
                Split at Cursor
              </span>
              <span className="text-[10px] text-zinc-500">S</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => {
              trimTargetEdgeAtTime(contextMenu.timeSecs, "start", contextMenu.target);
              setContextMenu(null);
            }}
            className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left hover:bg-indigo-600/30 cursor-pointer"
          >
            <span className="flex items-center gap-2">
              <ArrowRight className="h-3.5 w-3.5 text-emerald-400" />
              Trim Start to Cursor
            </span>
            <span className="text-[10px] text-zinc-500">[</span>
          </button>

          <button
            type="button"
            onClick={() => {
              trimTargetEdgeAtTime(contextMenu.timeSecs, "end", contextMenu.target);
              setContextMenu(null);
            }}
            className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left hover:bg-indigo-600/30 cursor-pointer"
          >
            <span className="flex items-center gap-2">
              <ArrowLeft className="h-3.5 w-3.5 text-amber-400" />
              Trim End to Cursor
            </span>
            <span className="text-[10px] text-zinc-500">]</span>
          </button>

          {contextMenu.target?.type === "clip" &&
            (() => {
              const targetId = contextMenu.target.id;
              const targetClip = clips.find((c) => c.id === targetId);
              if (!targetClip) return null;
              return (
                <>
                  <div className="my-1 border-t border-zinc-800" />
                  {targetClip.kind === "video" && (
                    <>
                      <button
                        type="button"
                        onClick={() => {
                          setContextMenu(null);
                          void handleDetachAudioInline(targetClip);
                        }}
                        className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left text-emerald-300 hover:bg-emerald-600/20 cursor-pointer"
                      >
                        <span className="flex items-center gap-2">
                          <Music className="h-3.5 w-3.5" />
                          Extract Audio in Timeline
                        </span>
                        <span className="text-[10px] text-zinc-500">D</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setContextMenu(null);
                          void handleFreezeFrameAtPlayhead();
                        }}
                        className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left hover:bg-indigo-600/30 cursor-pointer"
                      >
                        <span className="flex items-center gap-2">
                          <Snowflake className="h-3.5 w-3.5 text-sky-400" />
                          Insert Freeze Frame
                        </span>
                        <span className="text-[10px] text-zinc-500">F</span>
                      </button>
                    </>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      updateClip(targetClip.id, { muted: !targetClip.muted });
                      setContextMenu(null);
                    }}
                    className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left hover:bg-indigo-600/30 cursor-pointer"
                  >
                    <span className="flex items-center gap-2">
                      {targetClip.muted ? (
                        <Volume2 className="h-3.5 w-3.5 text-zinc-300" />
                      ) : (
                        <VolumeX className="h-3.5 w-3.5 text-red-400" />
                      )}
                      {targetClip.muted ? "Unmute Clip Audio" : "Mute Clip Audio"}
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      handleDuplicateSelectedClip();
                      setContextMenu(null);
                    }}
                    className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left hover:bg-indigo-600/30 cursor-pointer"
                  >
                    <span className="flex items-center gap-2">
                      <Copy className="h-3.5 w-3.5 text-zinc-300" />
                      Duplicate Clip
                    </span>
                    <span className="text-[10px] text-zinc-500">Cmd+D</span>
                  </button>
                </>
              );
            })()}

          {contextMenu.target?.type === "audio" && (
            <>
              <div className="my-1 border-t border-zinc-800" />
              <button
                type="button"
                onClick={() => {
                  syncAudioToActiveVideo(contextMenu.target!.type === "audio" ? contextMenu.target!.id : "", false);
                  setContextMenu(null);
                }}
                className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left text-indigo-300 hover:bg-indigo-600/25 cursor-pointer"
              >
                <span>Match Active Video Start</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  syncAudioToActiveVideo(contextMenu.target!.type === "audio" ? contextMenu.target!.id : "", true);
                  setContextMenu(null);
                }}
                className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left text-emerald-300 hover:bg-emerald-600/25 cursor-pointer"
              >
                <span>Match Active Video Length</span>
              </button>
            </>
          )}

          <div className="my-1 border-t border-zinc-800" />
          <button
            type="button"
            onClick={() => {
              const t = contextMenu.target;
              setContextMenu(null);
              if (!t) return;
              if (t.type === "clip") {
                const idx = clips.findIndex((c) => c.id === t.id);
                if (idx >= 0) removeClip(idx);
              } else if (t.type === "audio") {
                const at = audioTracks.find((a) => a.id === t.id);
                pushHistory();
                if (at?.linkedClipId) {
                  setClips((prev) =>
                    prev.map((c) => (c.id === at.linkedClipId ? { ...c, muted: false } : c))
                  );
                }
                setAudioTracks((prev) => prev.filter((a) => a.id !== t.id));
                setSelection(null);
              } else if (t.type === "overlay") {
                pushHistory();
                setOverlays((prev) => prev.filter((o) => o.id !== t.id));
                setSelection(null);
              } else if (t.type === "media_overlay") {
                pushHistory();
                setMediaOverlays((prev) => prev.filter((m) => m.id !== t.id));
                setSelection(null);
              }
            }}
            className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left text-red-400 hover:bg-red-500/20 cursor-pointer"
          >
            <span>Delete</span>
            <span className="text-[10px] text-zinc-500">Del</span>
          </button>
        </div>
      )}

      {/* Auto transcript of the timeline's speech into Track T1 captions */}
      {autoCaptionSources && (
        <div
          className="fixed inset-0 z-[60] flex items-center justify-center bg-black/70 p-6"
          onClick={() => setAutoCaptionSources(null)}
        >
          <div
            role="dialog"
            aria-label="Auto Captions"
            className="dark w-full max-w-xl rounded-2xl border border-zinc-800 bg-zinc-950 p-4 text-zinc-100 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="mb-3 flex items-center justify-between">
              <h3 className="text-sm font-semibold">Auto Captions</h3>
              <button
                type="button"
                aria-label="Close"
                onClick={() => setAutoCaptionSources(null)}
                className="rounded-lg p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 cursor-pointer"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <AutoTranscriptPanel
              jobs={autoCaptionSources}
              maxChars={42}
              emptyHint="Add a video clip with sound to the timeline first."
              onTranscribed={(perSource) => {
                const captions: TimelineOverlay[] = perSource
                  .flatMap((cues, i) => mapCuesToTimeline(cues, autoCaptionSources[i]))
                  .map((c) => ({
                    id: makeId(AUTO_CAPTION_ID_PREFIX),
                    text: c.text,
                    startSecs: c.startSecs,
                    endSecs: c.endSecs,
                    position: "bottom",
                    fontSize: 34,
                    colorHex: "#ffffff",
                    bgHex: "#0f172a",
                    opacity: 0.9,
                  }));
                if (captions.length === 0) {
                  setAutoCaptionSources(null);
                  setNotice("No speech was found on the timeline.");
                  return;
                }
                pushHistory();
                setOverlays((prev) => addAutoCaptions(prev, captions, replaceAutoCaptions));
                setAutoCaptionSources(null);
                setNotice(`Added ${captions.length} captions to Track T1.`);
              }}
            />
            <label className="mt-3 flex items-center gap-1.5 text-[11px] text-zinc-300">
              <input
                type="checkbox"
                checked={replaceAutoCaptions}
                onChange={(e) => setReplaceAutoCaptions(e.target.checked)}
              />
              Replace existing auto captions
            </label>
          </div>
        </div>
      )}

      {/* Built-in Offline TTS Voiceover Generator (inserts onto Audio Line + optional Track T1 captions) */}
      {showTtsVoiceover && (
        <TtsStudioModal
          onClose={() => setShowTtsVoiceover(false)}
          onInsertToTimeline={(res: TtsResult, scriptText: string, addCaptions: boolean) => {
            pushHistory();
            const startAt = Number(timelinePlayhead.toFixed(2));
            const dur = Math.max(0.5, Number(res.durationSecs.toFixed(2)));
            const label = `Voiceover (${res.voiceUsed})`;
            const track: TimelineAudioTrack = {
              id: makeId("aud"),
              path: res.outputPath,
              label,
              startAtSecs: startAt,
              trimInSecs: 0,
              trimOutSecs: dur,
              sourceDurationSecs: dur,
              volume: 1.0,
              fadeInSecs: 0.1,
              fadeOutSecs: 0.2,
              muted: false,
              eqBands: [0, 0, 0, 0, 0],
              laneIndex: 1,
            };
            setAudioTracks((prev) => [...prev, track]);
            setMediaBin((prev) => [
              ...prev,
              {
                id: makeId("bin"),
                kind: "audio",
                path: res.outputPath,
                fileName: `${label}.wav`,
                durationSecs: dur,
                sizeBytes: res.outputBytes,
                thumbnailDataUrl: null,
              },
            ]);
            setSelection({ type: "audio", id: track.id });
            invoke<number[]>("extract_audio_peaks", { mediaPath: res.outputPath, bins: 80 })
              .then((peaks) => {
                setAudioTracks((prev) =>
                  prev.map((a) => (a.id === track.id ? { ...a, peaks } : a))
                );
              })
              .catch(() => {});

            if (addCaptions && scriptText.trim()) {
              const words = scriptText.trim().split(/\s+/);
              const chunks: string[] = [];
              let cur = "";
              for (const w of words) {
                if (cur && cur.length + 1 + w.length > 42) {
                  chunks.push(cur);
                  cur = w;
                } else {
                  cur = cur ? `${cur} ${w}` : w;
                }
              }
              if (cur) chunks.push(cur);
              const segDur = dur / Math.max(1, chunks.length);
              const newCaps: TimelineOverlay[] = chunks.map((line, i) => ({
                id: makeId("ov"),
                text: line,
                startSecs: Number((startAt + i * segDur).toFixed(2)),
                endSecs: Number((startAt + (i + 1) * segDur).toFixed(2)),
                position: "bottom",
                fontSize: 34,
                colorHex: "#ffffff",
                bgHex: "#0f172a",
                opacity: 0.9,
              }));
              setOverlays((prev) => [...prev, ...newCaps]);
            }
            setNotice(
              `Added ${dur.toFixed(1)}s offline voiceover to Audio Line A2${
                addCaptions ? " + synced Track T1 captions" : ""
              }!`
            );
          }}
        />
      )}

      {/* Built-in Keyboard Shortcuts Cheatsheet Overlay (?) */}
      {showShortcutsHelp && (
        <div
          onClick={() => setShowShortcutsHelp(false)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-lg rounded-2xl border border-zinc-700 bg-zinc-900 p-5 shadow-2xl space-y-4"
          >
            <div className="flex items-center justify-between border-b border-zinc-800 pb-3">
              <div className="flex items-center gap-2">
                <Keyboard className="h-4 w-4 text-indigo-400" />
                <h3 className="text-sm font-semibold text-zinc-100">
                  Video Editor Keyboard Shortcuts
                </h3>
              </div>
              <button
                type="button"
                onClick={() => setShowShortcutsHelp(false)}
                className="rounded-lg p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 cursor-pointer"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs">
              {[
                ["Space", "Play / Pause (Video + all Audio)"],
                ["Left / Right", "Scrub 0.1s (Shift = 1.0s)"],
                ["J / K / L", "Shuttle Back / Pause / Forward"],
                ["S", "Split Video or Audio at Playhead"],
                ["[ or I", "Trim Start (Video or Audio)"],
                ["] or O", "Trim End (Video or Audio)"],
                ["D", "Extract Audio to Dedicated Line A1"],
                ["Alt + Left / Right", "Move Audio Back / Forward"],
                ["Alt + Up / Down", "Move Audio Across Lanes"],
                ["M", "Mute / Unmute Video or Audio"],
                ["C", "Toggle Crop / Ken Burns Mode"],
                ["F", "Insert Freeze Frame at Playhead"],
                ["Cmd/Ctrl + D", "Duplicate Video or Audio"],
                ["Cmd/Ctrl + Z / Shift+Z", "Undo / Redo"],
                ["+ / - / Cmd+Scroll", "Zoom Timeline In / Out"],
                ["Delete / Backspace", "Delete Selected Item"],
              ].map(([key, desc]) => (
                <div
                  key={key}
                  className="flex items-center justify-between gap-2 rounded-lg border border-zinc-800 bg-zinc-950/70 px-2.5 py-1.5"
                >
                  <span className="text-zinc-300">{desc}</span>
                  <kbd className="rounded bg-zinc-800 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-indigo-300 shrink-0">
                    {key}
                  </kbd>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
