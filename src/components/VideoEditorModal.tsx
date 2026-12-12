import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  ArrowRight,
  Clapperboard,
  Crop,
  Download,
  Film,
  FolderOpen,
  ImagePlus,
  Loader2,
  Maximize2,
  Music,
  Pause,
  Play,
  Plus,
  Redo2,
  Save,
  Scissors,
  Shuffle,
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
  DEFAULT_SETTINGS,
  DetachedAudioResult,
  ExportCodec,
  ExportQuality,
  FileMetadata,
  KenBurnsPreset,
  NormalizedCrop,
  TimelineAudioTrack,
  TimelineClip,
  TimelineOverlay,
  TimelineProgressEvent,
  TimelineProject,
  TimelineRenderResult,
  TimelineTransition,
  TransitionInfo,
  VideoColorFilter,
  formatBytes,
} from "../types";
import {
  chooseRulerStep,
  computeTimelineLayout,
  effectiveClipDuration,
  formatTimecode,
  locateTimelinePosition,
  pxToTime,
  timeToPx,
} from "../timelineUtils";
import { buildVideoCssFilter } from "../videoFilterPreview";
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
  | null;

type CropModeKind = "off" | "fill" | "ken_burns_start" | "ken_burns_end";

interface HistorySnapshot {
  clips: TimelineClip[];
  transitions: TimelineTransition[];
  audioTracks: TimelineAudioTrack[];
  overlays: TimelineOverlay[];
}

const ASPECT_PRESETS = [
  { label: "1080p 16:9", width: 1920, height: 1080 },
  { label: "4K 16:9", width: 3840, height: 2160 },
  { label: "9:16 Reels/TikTok", width: 1080, height: 1920 },
  { label: "1:1 Square", width: 1080, height: 1080 },
  { label: "4:5 Portrait", width: 1080, height: 1350 },
];

const TRACK_HEADER_W = 44;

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

  const [clips, setClips] = useState<TimelineClip[]>([]);
  const [transitions, setTransitions] = useState<TimelineTransition[]>([]);
  const [audioTracks, setAudioTracks] = useState<TimelineAudioTrack[]>([]);
  const [overlays, setOverlays] = useState<TimelineOverlay[]>([]);
  const [transitionCatalog, setTransitionCatalog] = useState<TransitionInfo[]>([]);
  const [transitionSearch, setTransitionSearch] = useState("");
  const [selection, setSelection] = useState<Selection>(null);

  // Undo / Redo stacks
  const [undoStack, setUndoStack] = useState<HistorySnapshot[]>([]);
  const [redoStack, setRedoStack] = useState<HistorySnapshot[]>([]);

  const pushHistory = useCallback(() => {
    setUndoStack((prev) => [
      ...prev.slice(-39),
      { clips, transitions, audioTracks, overlays },
    ]);
    setRedoStack([]);
  }, [clips, transitions, audioTracks, overlays]);

  const handleUndo = useCallback(() => {
    setUndoStack((prev) => {
      if (prev.length === 0) return prev;
      const last = prev[prev.length - 1];
      setRedoStack((r) => [...r, { clips, transitions, audioTracks, overlays }]);
      setClips(last.clips);
      setTransitions(last.transitions);
      setAudioTracks(last.audioTracks);
      setOverlays(last.overlays);
      return prev.slice(0, -1);
    });
  }, [clips, transitions, audioTracks, overlays]);

  const handleRedo = useCallback(() => {
    setRedoStack((prev) => {
      if (prev.length === 0) return prev;
      const next = prev[prev.length - 1];
      setUndoStack((u) => [...u, { clips, transitions, audioTracks, overlays }]);
      setClips(next.clips);
      setTransitions(next.transitions);
      setAudioTracks(next.audioTracks);
      setOverlays(next.overlays);
      return prev.slice(0, -1);
    });
  }, [clips, transitions, audioTracks, overlays]);

  // Live preview & precision timeline state
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const audioRefs = useRef<Record<string, HTMLAudioElement | null>>({});
  const timelineScrollRef = useRef<HTMLDivElement | null>(null);
  const rulerRef = useRef<HTMLDivElement | null>(null);
  const scrubbingRef = useRef(false);

  const [pxPerSec, setPxPerSec] = useState(52);
  const [hoverTime, setHoverTime] = useState<number | null>(null);
  const [activeClipIdx, setActiveClipIdx] = useState(0);
  const [clipLocalTime, setClipLocalTime] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [transitionFlash, setTransitionFlash] = useState(false);

  // Flexible direct-drag crop studio state
  const [cropMode, setCropMode] = useState<CropModeKind>("off");
  const [cropAspectLock, setCropAspectLock] = useState<CropAspectLock>("free");
  const [cropSizeLocked, setCropSizeLocked] = useState(false);
  const [cropGuideMode, setCropGuideMode] = useState<CropGuideMode>("thirds");

  // Direct-drag timeline edge trim / audio slide state
  const dragOpRef = useRef<
    | null
    | { kind: "clip_left"; id: string; startX: number; origIn: number; origOut: number; srcDur: number }
    | { kind: "clip_right"; id: string; startX: number; origIn: number; origOut: number; srcDur: number; isStill: boolean; origDur: number }
    | { kind: "audio_move"; id: string; startX: number; origStart: number }
    | { kind: "audio_left"; id: string; startX: number; origIn: number; origOut: number; origStart: number; srcDur: number }
    | { kind: "audio_right"; id: string; startX: number; origIn: number; origOut: number; srcDur: number }
  >(null);

  // Export & status
  const [exporting, setExporting] = useState(false);
  const [exportPercent, setExportPercent] = useState(0);
  const [exportStage, setExportStage] = useState("");
  const [busyMsg, setBusyMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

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

  const seekToTimelineTime = useCallback(
    (targetSecs: number) => {
      const clamped = Math.max(0, Math.min(layout.totalSecs, targetSecs));
      const { clipIndex, localSecs } = locateTimelinePosition(layout.items, clamped);
      setActiveClipIdx(clipIndex);
      setClipLocalTime(localSecs);
      const c = clips[clipIndex];
      if (c && c.kind === "video" && videoRef.current) {
        const mediaTime = (c.inSecs || 0) + localSecs * Math.max(0.25, c.speed || 1);
        if (Math.abs(videoRef.current.currentTime - mediaTime) > 0.04) {
          videoRef.current.currentTime = Math.max(0, mediaTime);
        }
      }
    },
    [layout, clips]
  );

  const addMediaFiles = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return;
    setBusyMsg(`Loading ${paths.length} clip(s)...`);
    setError(null);
    try {
      const metas = await invoke<FileMetadata[]>("inspect_paths", { paths });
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

  // Sync video element properties
  useEffect(() => {
    const v = videoRef.current;
    if (!v || !activeClip || activeClip.kind !== "video") return;
    v.playbackRate = Math.min(4, Math.max(0.25, activeClip.speed || 1));
    v.muted = activeClip.muted;
    v.volume = Math.min(1, Math.max(0, activeClip.volume));
  }, [activeClip]);

  // Auto-advance still images & title cards during playback
  useEffect(() => {
    if (!isPlaying || !activeClip || activeClip.kind === "video") return;
    const dur = effectiveClipDuration(activeClip);
    const id = window.setInterval(() => {
      setClipLocalTime((prev) => {
        const next = prev + 0.05;
        if (next >= dur) {
          if (activeClipIdx + 1 < clips.length) {
            setTransitionFlash(true);
            setTimeout(() => setTransitionFlash(false), 240);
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
  }, [isPlaying, activeClip, activeClipIdx, clips.length]);

  // Synchronize independent Track A1 audio tracks with timelinePlayhead
  useEffect(() => {
    for (const at of audioTracks) {
      const el = audioRefs.current[at.id];
      if (!el) continue;
      el.volume = Math.min(1, Math.max(0, at.volume));
      const clipLen =
        at.trimOutSecs > at.trimInSecs + 0.05
          ? at.trimOutSecs - at.trimInSecs
          : (at.sourceDurationSecs ?? 30) - at.trimInSecs;
      const endT = at.startAtSecs + Math.max(0.1, clipLen);
      const inRange = timelinePlayhead >= at.startAtSecs && timelinePlayhead < endT;
      if (isPlaying && inRange) {
        const desired = at.trimInSecs + (timelinePlayhead - at.startAtSecs);
        if (Math.abs(el.currentTime - desired) > 0.22) {
          el.currentTime = Math.max(0, desired);
        }
        if (el.paused) void el.play().catch(() => {});
      } else if (!el.paused) {
        el.pause();
      }
    }
  }, [isPlaying, timelinePlayhead, audioTracks]);

  // Global pointer handlers for direct-drag timeline edge trim & audio slide
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      const op = dragOpRef.current;
      if (!op) return;
      const dx = e.clientX - op.startX;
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
        const nextStart = Math.max(0, op.origStart + dt);
        setAudioTracks((prev) =>
          prev.map((a) =>
            a.id === op.id ? { ...a, startAtSecs: Number(nextStart.toFixed(2)) } : a
          )
        );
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
      }
    };
    const onUp = () => {
      dragOpRef.current = null;
      scrubbingRef.current = false;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [pxPerSec]);

  const togglePlay = useCallback(() => {
    if (clips.length === 0) return;
    if (isPlaying) {
      videoRef.current?.pause();
      setIsPlaying(false);
    } else {
      setIsPlaying(true);
      if (activeClip?.kind === "video" && videoRef.current) {
        const startT = activeClip.inSecs || 0;
        const endT =
          activeClip.outSecs > startT + 0.05
            ? activeClip.outSecs
            : activeClip.sourceDurationSecs || videoRef.current.duration || 0;
        if (
          videoRef.current.currentTime < startT ||
          (endT > 0 && videoRef.current.currentTime >= endT - 0.05)
        ) {
          videoRef.current.currentTime = startT;
        }
        void videoRef.current.play().catch(() => {});
      }
    }
  }, [clips.length, isPlaying, activeClip]);

  const handleVideoTimeUpdate = () => {
    const v = videoRef.current;
    if (!v || !activeClip || activeClip.kind !== "video") return;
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
        setTransitionFlash(true);
        setTimeout(() => setTransitionFlash(false), 240);
        setActiveClipIdx((idx) => idx + 1);
        setClipLocalTime(0);
      } else {
        v.pause();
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

  // Split selected audio OR active video clip at exact playhead cursor
  const handleSplitAtPlayhead = useCallback(() => {
    if (selection?.type === "audio") {
      const at = audioTracks.find((a) => a.id === selection.id);
      if (!at) return;
      const offsetInAudio = timelinePlayhead - at.startAtSecs;
      const clipLen =
        (at.trimOutSecs > at.trimInSecs ? at.trimOutSecs : at.sourceDurationSecs ?? 30) -
        at.trimInSecs;
      if (offsetInAudio <= 0.15 || offsetInAudio >= clipLen - 0.15) {
        setNotice("Move the playhead cursor inside the audio strip to split it.");
        return;
      }
      pushHistory();
      const splitMedia = Number((at.trimInSecs + offsetInAudio).toFixed(2));
      const first: TimelineAudioTrack = { ...at, trimOutSecs: splitMedia };
      const second: TimelineAudioTrack = {
        ...at,
        id: makeId("aud"),
        startAtSecs: Number(timelinePlayhead.toFixed(2)),
        trimInSecs: splitMedia,
      };
      setAudioTracks((prev) =>
        prev.flatMap((a) => (a.id === at.id ? [first, second] : [a]))
      );
      setSelection({ type: "audio", id: second.id });
      setNotice(`Split audio track at ${formatTimecode(timelinePlayhead)}`);
      return;
    }

    if (!activeClip || activeClip.kind !== "video") return;
    const splitAt =
      (activeClip.inSecs || 0) + clipLocalTime * Math.max(0.25, activeClip.speed || 1);
    const endT =
      activeClip.outSecs > activeClip.inSecs + 0.1
        ? activeClip.outSecs
        : activeClip.sourceDurationSecs || 5;
    if (splitAt <= activeClip.inSecs + 0.15 || splitAt >= endT - 0.15) {
      setNotice("Move the playhead cursor inside the video clip to split it.");
      return;
    }
    pushHistory();
    const first: TimelineClip = { ...activeClip, outSecs: Number(splitAt.toFixed(2)) };
    const second: TimelineClip = {
      ...activeClip,
      id: makeId("clip"),
      inSecs: Number(splitAt.toFixed(2)),
      outSecs: endT,
    };
    setClips((prev) => {
      const next = [...prev];
      next.splice(activeClipIdx, 1, first, second);
      return next;
    });
    setTransitions((prev) => {
      const next = [...prev];
      next.splice(activeClipIdx, 0, { kind: "none", durationSecs: 0.5 });
      return next;
    });
    setSelection({ type: "clip", id: second.id });
    setNotice(`Split video clip at ${formatTimecode(timelinePlayhead)}`);
  }, [
    selection,
    audioTracks,
    timelinePlayhead,
    activeClip,
    clipLocalTime,
    activeClipIdx,
    pushHistory,
  ]);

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
      if (e.key === " ") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === "s" || e.key === "S") {
        e.preventDefault();
        handleSplitAtPlayhead();
      } else if ((e.key === "d" || e.key === "D") && activeClip?.kind === "video") {
        e.preventDefault();
        void handleDetachAudioInline(activeClip);
      } else if (e.key === "c" || e.key === "C") {
        e.preventDefault();
        setCropMode((m) => (m === "off" ? "fill" : "off"));
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        seekToTimelineTime(timelinePlayhead - (e.shiftKey ? 1 : 0.25));
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        seekToTimelineTime(timelinePlayhead + (e.shiftKey ? 1 : 0.25));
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
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    handleUndo,
    handleRedo,
    togglePlay,
    handleSplitAtPlayhead,
    handleDetachAudioInline,
    activeClip,
    seekToTimelineTime,
    timelinePlayhead,
    selection,
    clips,
    audioTracks,
    pushHistory,
  ]);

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
      setActiveClipIdx(0);
      setClipLocalTime(0);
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

  // Calibrated time ruler ticks
  const rulerTotalSecs = Math.max(12, Math.ceil(layout.totalSecs + 4));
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

      {/* Hidden Audio Elements for Synchronized Track A1 Playback */}
      {audioTracks.map((at) => (
        <audio
          key={at.id}
          ref={(el) => {
            audioRefs.current[at.id] = el;
          }}
          src={convertFileSrc(at.path)}
          preload="auto"
        />
      ))}

      {/* Upper Split: Live Multi-Clip Monitor + Context Inspector */}
      <div className="flex flex-1 min-h-0 overflow-hidden">
        {/* Live Preview Monitor */}
        <div className="flex-1 flex flex-col bg-black/90 min-w-0">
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
                className={`relative inline-flex max-h-full max-w-full overflow-hidden rounded-lg transition-opacity duration-200 ${
                  transitionFlash ? "opacity-40" : "opacity-100"
                }`}
              >
                {activeClip.kind === "video" ? (
                  <video
                    key={activeClip.id}
                    ref={videoRef}
                    src={convertFileSrc(activeClip.path)}
                    onLoadedMetadata={() => {
                      if (!videoRef.current) return;
                      const seekT =
                        (activeClip.inSecs || 0) +
                        clipLocalTime * Math.max(0.25, activeClip.speed || 1);
                      videoRef.current.currentTime = Math.max(0, seekT);
                      if (isPlaying) void videoRef.current.play().catch(() => {});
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
                    className="max-h-[42vh] max-w-full rounded-lg cursor-pointer"
                  />
                ) : activeClip.kind === "image" ? (
                  <img
                    src={convertFileSrc(activeClip.path)}
                    alt={activeClip.fileName ?? "Photo"}
                    style={{
                      filter: activePreviewCss === "none" ? undefined : activePreviewCss,
                    }}
                    className="max-h-[42vh] max-w-full rounded-lg object-contain"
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

                {overlays
                  .filter(
                    (o) =>
                      o.text.trim() &&
                      timelinePlayhead >= o.startSecs &&
                      timelinePlayhead <= o.endSecs
                  )
                  .map((o) => (
                    <div
                      key={o.id}
                      className="pointer-events-none absolute inset-x-4 bottom-4 flex justify-center"
                    >
                      <span className="rounded-lg bg-black/75 px-3 py-1 text-sm font-semibold text-white shadow-lg">
                        {o.text}
                      </span>
                    </div>
                  ))}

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
            <div className="flex items-center gap-2.5">
              <button
                type="button"
                onClick={togglePlay}
                disabled={clips.length === 0}
                className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-600 text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
                title="Play / Pause (Space)"
              >
                {isPlaying ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4 ml-0.5" />}
              </button>
              <span className="rounded bg-zinc-950 border border-zinc-800 px-2 py-0.5 font-mono text-xs text-rose-400 font-semibold">
                {formatTimecode(timelinePlayhead)}
              </span>
              <span className="font-mono text-[11px] text-zinc-500">
                / {formatTimecode(layout.totalSecs)}
              </span>
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={clips.length === 0}
                onClick={handleSplitAtPlayhead}
                className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                title="Split selected video or audio at playhead cursor (S)"
              >
                <Scissors className="h-3.5 w-3.5 text-amber-400" />
                Split (S)
              </button>
              {activeClip?.kind === "video" && (
                <button
                  type="button"
                  onClick={() => void handleDetachAudioInline(activeClip)}
                  className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] font-medium text-emerald-300 hover:bg-emerald-500/25 cursor-pointer"
                  title="Instantly detach audio onto Track A1 with waveform for independent trimming (D)"
                >
                  <Music className="h-3.5 w-3.5" />
                  Detach Audio (D)
                </button>
              )}
              {activeClip && activeClip.kind !== "title_card" && (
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
              )}
            </div>
          </div>
        </div>

        {/* Right Context Inspector */}
        <div className="w-80 shrink-0 border-l border-zinc-800 bg-zinc-950 overflow-y-auto p-4 space-y-4">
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
                Tip: Drag the green bar on Track A1 to slide timing, or drag its left/right edges to trim directly.
              </p>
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
                  <div className="font-semibold text-zinc-400 flex items-center gap-1">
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

      {/* Bottom Precision Multi-Track Timeline with Calibrated Time Bar & Draggable Playhead Cursor */}
      <div className="h-64 shrink-0 border-t border-zinc-800 bg-zinc-950 flex flex-col">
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
              onClick={() => {
                const txt = window.prompt("Overlay caption text:", "Scene 1");
                if (!txt || !txt.trim()) return;
                pushHistory();
                const ov: TimelineOverlay = {
                  id: makeId("ov"),
                  text: txt.trim(),
                  startSecs: Number(timelinePlayhead.toFixed(1)),
                  endSecs: Number((timelinePlayhead + 3).toFixed(1)),
                };
                setOverlays((prev) => [...prev, ov]);
              }}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5 text-amber-400" />
              + Caption
            </button>
          </div>

          <div className="flex items-center gap-2 text-[11px] text-zinc-400">
            <ZoomIn className="h-3.5 w-3.5" />
            <input
              type="range"
              min={20}
              max={120}
              step={4}
              value={pxPerSec}
              onChange={(e) => setPxPerSec(Number(e.target.value))}
              className="w-24 accent-indigo-500"
              title="Zoom timeline scale"
            />
            <button
              type="button"
              onClick={() => {
                const containerW = (timelineScrollRef.current?.clientWidth ?? 900) - TRACK_HEADER_W - 40;
                if (layout.totalSecs > 0.5) {
                  setPxPerSec(Math.max(20, Math.min(120, Math.floor(containerW / (layout.totalSecs + 1)))));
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
              <div className="relative -translate-x-1/2 flex flex-col items-center">
                <div className="rounded bg-rose-600 px-1.5 py-0.5 font-mono text-[9px] font-bold text-white shadow-md whitespace-nowrap">
                  {formatTimecode(timelinePlayhead)}
                </div>
                <div className="h-0 w-0 border-x-4 border-t-4 border-x-transparent border-t-rose-600" />
              </div>
              <div className="absolute top-6 bottom-0 left-0 w-0.5 -translate-x-1/2 bg-rose-500 shadow-[0_0_6px_rgba(244,63,94,0.8)]" />
            </div>

            {/* Track V1: Proportional Continuous Small-Video Filmstrips + Direct-Drag Trim Handles */}
            <div className="flex h-20 border-b border-zinc-800/80 bg-zinc-950/60">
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
                        onClick={() => {
                          setActiveClipIdx(idx);
                          setClipLocalTime(0);
                          setSelection({ type: "clip", id: c.id });
                        }}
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

            {/* Track A1: Proportional Green Audio Waveform Strips (Direct-Drag Slide & Trim) */}
            <div className="flex h-14 border-b border-zinc-800/80 bg-zinc-950/40">
              <div
                className="shrink-0 border-r border-zinc-800 flex items-center justify-center text-[10px] font-bold text-emerald-400"
                style={{ width: `${TRACK_HEADER_W}px` }}
              >
                A1
              </div>
              <div className="relative flex-1">
                {audioTracks.map((at) => {
                  const clipLen = Math.max(
                    0.2,
                    (at.trimOutSecs > at.trimInSecs ? at.trimOutSecs : at.sourceDurationSecs ?? 10) -
                      at.trimInSecs
                  );
                  const leftPx = timeToPx(at.startAtSecs, pxPerSec);
                  const widthPx = Math.max(44, timeToPx(clipLen, pxPerSec));
                  const isSel = selection?.type === "audio" && selection.id === at.id;
                  const peaks = at.peaks && at.peaks.length > 0 ? at.peaks : Array(40).fill(0.35);

                  return (
                    <div
                      key={at.id}
                      onClick={() => setSelection({ type: "audio", id: at.id })}
                      onPointerDown={(e) => {
                        pushHistory();
                        dragOpRef.current = {
                          kind: "audio_move",
                          id: at.id,
                          startX: e.clientX,
                          origStart: at.startAtSecs,
                        };
                      }}
                      style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                      className={`absolute top-1.5 bottom-1.5 rounded-lg border overflow-hidden cursor-grab active:cursor-grabbing ${
                        isSel
                          ? "border-emerald-300 bg-emerald-950/80 ring-2 ring-emerald-500/40 z-10"
                          : "border-emerald-500/40 bg-emerald-950/55 hover:border-emerald-400/70"
                      }`}
                    >
                      {/* Real Audio Waveform Peak Bars */}
                      <div className="pointer-events-none absolute inset-0 flex items-end gap-[1px] px-1 pb-1 pt-3 opacity-65">
                        {peaks.map((p, i) => (
                          <div
                            key={i}
                            className="flex-1 rounded-t bg-emerald-400"
                            style={{ height: `${Math.max(12, Math.round(p * 100))}%` }}
                          />
                        ))}
                      </div>

                      {/* Left Direct-Drag Audio Trim Handle */}
                      <div
                        onPointerDown={(e) => {
                          e.stopPropagation();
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

                      <div className="relative z-10 flex items-center justify-between px-2 pt-0.5 text-[9px] font-semibold text-emerald-100 pointer-events-none">
                        <span className="truncate">{at.label}</span>
                        <span className="ml-1 shrink-0 opacity-80">{clipLen.toFixed(1)}s</span>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>

            {/* Track T1: Timed Text / Caption Overlays */}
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
                  const widthPx = Math.max(54, timeToPx(Math.max(0.5, ov.endSecs - ov.startSecs), pxPerSec));
                  return (
                    <div
                      key={ov.id}
                      style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                      className="absolute top-1 bottom-1 flex items-center justify-between gap-1 rounded-md border border-amber-500/40 bg-amber-500/15 px-2 text-[10px] text-amber-200"
                    >
                      <span className="truncate">{ov.text}</span>
                      <button
                        type="button"
                        onClick={() => {
                          pushHistory();
                          setOverlays((prev) => prev.filter((o) => o.id !== ov.id));
                        }}
                        className="text-amber-300 hover:text-red-400 cursor-pointer"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
