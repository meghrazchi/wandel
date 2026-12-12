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
  ImagePlus,
  Loader2,
  Music,
  Pause,
  Play,
  Plus,
  Scissors,
  Shuffle,
  Sparkles,
  Trash2,
  Type,
  Volume2,
  VolumeX,
  Wand2,
  X,
} from "lucide-react";
import {
  DEFAULT_SETTINGS,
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
  formatDuration,
} from "../types";
import { buildVideoCssFilter } from "../videoFilterPreview";
import { InteractiveCropOverlay } from "./InteractiveCropBox";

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

const ASPECT_PRESETS = [
  { label: "1080p 16:9", width: 1920, height: 1080 },
  { label: "4K 16:9", width: 3840, height: 2160 },
  { label: "9:16 Reels/TikTok", width: 1080, height: 1920 },
  { label: "1:1 Square", width: 1080, height: 1080 },
  { label: "4:5 Portrait", width: 1080, height: 1350 },
];

function makeId(prefix: string): string {
  return `${prefix}_${Math.random().toString(36).slice(2, 9)}`;
}

function effectiveClipDuration(c: TimelineClip): number {
  if (c.kind === "image" || c.kind === "title_card") {
    return Math.max(0.5, c.durationSecs || 3.5);
  }
  const src = c.sourceDurationSecs || c.durationSecs || 5;
  const end = c.outSecs > c.inSecs + 0.05 ? Math.min(c.outSecs, src) : src;
  const raw = Math.max(0.1, end - Math.max(0, c.inSecs));
  return raw / Math.max(0.25, c.speed || 1);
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

  // Live preview state
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const audioRefs = useRef<Record<string, HTMLAudioElement | null>>({});
  const [activeClipIdx, setActiveClipIdx] = useState(0);
  const [clipLocalTime, setClipLocalTime] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [cropMode, setCropMode] = useState(false);
  const [transitionFlash, setTransitionFlash] = useState(false);

  // Export state
  const [exporting, setExporting] = useState(false);
  const [exportPercent, setExportPercent] = useState(0);
  const [exportStage, setExportStage] = useState("");
  const [busyMsg, setBusyMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Load 46 transitions catalog on mount
  useEffect(() => {
    invoke<TransitionInfo[]>("list_video_transitions")
      .then(setTransitionCatalog)
      .catch(() => {});
  }, []);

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

      // Generate filmstrips in background for video clips
      for (const nc of newClips) {
        if (nc.kind === "video") {
          invoke<string>("generate_clip_filmstrip", { videoPath: nc.path, frames: 5 })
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
    // Only seed on initial open
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Compute timeline clip start offsets & total duration
  const clipOffsets = useMemo(() => {
    const starts: number[] = [];
    let t = 0;
    for (let i = 0; i < clips.length; i++) {
      starts.push(t);
      const dur = effectiveClipDuration(clips[i]);
      const tr = i < transitions.length ? transitions[i] : null;
      const overlap =
        tr && tr.kind !== "none" ? Math.min(tr.durationSecs, dur * 0.45) : 0;
      t += Math.max(0.1, dur - (i < clips.length - 1 ? overlap : 0));
    }
    return { starts, total: t };
  }, [clips, transitions]);

  const activeClip = clips[activeClipIdx] ?? null;

  // Sync video playback rate, volume, trim bounds, and continuous multi-clip advance
  useEffect(() => {
    const v = videoRef.current;
    if (!v || !activeClip || activeClip.kind !== "video") return;
    v.playbackRate = Math.min(4, Math.max(0.25, activeClip.speed || 1));
    v.muted = activeClip.muted;
    v.volume = Math.min(1, Math.max(0, activeClip.volume));
  }, [activeClip]);

  // Auto-play still images / title cards during live preview
  useEffect(() => {
    if (!isPlaying || !activeClip) return;
    if (activeClip.kind === "video") return;
    const dur = effectiveClipDuration(activeClip);
    const id = window.setInterval(() => {
      setClipLocalTime((prev) => {
        const next = prev + 0.05;
        if (next >= dur) {
          if (activeClipIdx + 1 < clips.length) {
            setTransitionFlash(true);
            setTimeout(() => setTransitionFlash(false), 260);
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

  // Synchronize independent Track A1 audio elements with timeline playhead
  const timelinePlayhead =
    (clipOffsets.starts[activeClipIdx] ?? 0) + clipLocalTime;

  useEffect(() => {
    for (const at of audioTracks) {
      const el = audioRefs.current[at.id];
      if (!el) continue;
      el.volume = Math.min(1, Math.max(0, at.volume));
      const endT =
        at.trimOutSecs > at.trimInSecs + 0.05
          ? at.startAtSecs + (at.trimOutSecs - at.trimInSecs)
          : at.startAtSecs + (at.sourceDurationSecs ?? 600);
      const inRange = timelinePlayhead >= at.startAtSecs && timelinePlayhead < endT;
      if (isPlaying && inRange) {
        const desired = at.trimInSecs + (timelinePlayhead - at.startAtSecs);
        if (Math.abs(el.currentTime - desired) > 0.25) {
          el.currentTime = Math.max(0, desired);
        }
        if (el.paused) void el.play().catch(() => {});
      } else if (!el.paused) {
        el.pause();
      }
    }
  }, [isPlaying, timelinePlayhead, audioTracks]);

  const togglePlay = () => {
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
  };

  const handleVideoTimeUpdate = () => {
    const v = videoRef.current;
    if (!v || !activeClip || activeClip.kind !== "video") return;
    const startT = activeClip.inSecs || 0;
    const endT =
      activeClip.outSecs > startT + 0.05
        ? activeClip.outSecs
        : activeClip.sourceDurationSecs || v.duration || 0;
    setClipLocalTime(Math.max(0, (v.currentTime - startT) / Math.max(0.25, activeClip.speed || 1)));
    if (isPlaying && endT > 0 && v.currentTime >= endT - 0.04) {
      if (activeClipIdx + 1 < clips.length) {
        setTransitionFlash(true);
        setTimeout(() => setTransitionFlash(false), 260);
        setActiveClipIdx((idx) => idx + 1);
        setClipLocalTime(0);
      } else {
        v.pause();
        setIsPlaying(false);
      }
    }
  };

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
    const list = Array.isArray(picked) ? picked : [picked];
    await addMediaFiles(list);
  };

  const handleAddTitleCard = () => {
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
    const paths = Array.isArray(picked) ? picked : [picked];
    const metas = await invoke<FileMetadata[]>("inspect_paths", { paths });
    const newTracks: TimelineAudioTrack[] = metas.map((m) => ({
      id: makeId("aud"),
      path: m.path,
      label: m.fileName,
      startAtSecs: 0,
      trimInSecs: 0,
      trimOutSecs: m.durationSecs ?? 0,
      sourceDurationSecs: m.durationSecs ?? 30,
      volume: 0.85,
      fadeInSecs: 0.5,
      fadeOutSecs: 1.0,
    }));
    setAudioTracks((prev) => [...prev, ...newTracks]);
    if (newTracks[0]) setSelection({ type: "audio", id: newTracks[0].id });
  };

  const handleExtractSoundFromClip = async (clip: TimelineClip) => {
    if (clip.kind !== "video") return;
    const dest = await save({
      title: "Save Extracted Audio Track (.m4a)",
      defaultPath: (clip.fileName ?? "clip").replace(/\.[^.]+$/, "_audio.m4a"),
      filters: [{ name: "AAC Audio", extensions: ["m4a"] }],
    });
    if (!dest) return;
    setBusyMsg("Extracting sound to Audio Track A1...");
    setError(null);
    try {
      const [dur] = await invoke<[number, number]>("extract_clip_audio", {
        videoPath: clip.path,
        outputAudioPath: dest,
      });
      const clipIdx = clips.findIndex((c) => c.id === clip.id);
      const startAt = clipIdx >= 0 ? clipOffsets.starts[clipIdx] ?? 0 : 0;
      const track: TimelineAudioTrack = {
        id: makeId("aud"),
        path: dest,
        label: `Audio: ${clip.fileName ?? "Clip"}`,
        startAtSecs: Number(startAt.toFixed(2)),
        trimInSecs: clip.inSecs,
        trimOutSecs: clip.outSecs > clip.inSecs + 0.05 ? Math.min(clip.outSecs, dur) : dur,
        sourceDurationSecs: dur,
        volume: 1,
        fadeInSecs: 0,
        fadeOutSecs: 0,
      };
      // Mute original video clip so user can trim video & extracted sound independently
      setClips((prev) => prev.map((c) => (c.id === clip.id ? { ...c, muted: true } : c)));
      setAudioTracks((prev) => [...prev, track]);
      setSelection({ type: "audio", id: track.id });
      setNotice("Extracted audio to Track A1 & muted source clip. Trim both independently!");
    } catch (err) {
      setError(`Extract sound failed: ${String(err)}`);
    } finally {
      setBusyMsg(null);
    }
  };

  const handleSplitActiveClip = () => {
    if (!activeClip || activeClip.kind !== "video") return;
    const v = videoRef.current;
    const splitAt = v ? v.currentTime : activeClip.inSecs + clipLocalTime;
    const endT =
      activeClip.outSecs > activeClip.inSecs + 0.1
        ? activeClip.outSecs
        : activeClip.sourceDurationSecs || 5;
    if (splitAt <= activeClip.inSecs + 0.15 || splitAt >= endT - 0.15) {
      setNotice("Move the playhead inside the clip before splitting.");
      return;
    }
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
    setNotice(`Split clip at ${splitAt.toFixed(2)}s`);
  };

  const updateClip = (id: string, patch: Partial<TimelineClip>) => {
    setClips((prev) => prev.map((c) => (c.id === id ? { ...c, ...patch } : c)));
  };

  const removeClip = (idx: number) => {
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

  return (
    <div className="fixed inset-0 z-50 flex flex-col bg-zinc-950 text-zinc-100">
      {/* Top Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-900/90 px-4 py-2.5">
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-500/20 text-indigo-400">
            <Clapperboard className="h-4 w-4" />
          </div>
          <div>
            <h2 className="text-sm font-semibold text-zinc-100">Wandel Video Editor Studio</h2>
            <p className="text-[10px] text-zinc-400">
              {clips.length} clip{clips.length === 1 ? "" : "s"} | {formatDuration(clipOffsets.total)} total | GPU Accelerated
            </p>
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

      {/* Hidden Audio Elements for Synchronized Track A1 Preview */}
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
          <div className="flex-1 flex items-center justify-center p-4 min-h-0 relative overflow-hidden">
            {!activeClip ? (
              <div className="flex flex-col items-center gap-3 text-center max-w-sm">
                <Film className="h-10 w-10 text-zinc-700" />
                <p className="text-sm font-medium text-zinc-300">
                  Start your movie by adding video clips, photos, or title cards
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
                      videoRef.current.currentTime = activeClip.inSecs || 0;
                      if (isPlaying) void videoRef.current.play().catch(() => {});
                    }}
                    onTimeUpdate={handleVideoTimeUpdate}
                    onClick={cropMode ? undefined : togglePlay}
                    style={{
                      filter: activePreviewCss === "none" ? undefined : activePreviewCss,
                      transform:
                        activeClip.rotate || activeClip.flipH || activeClip.flipV
                          ? `rotate(${activeClip.rotate}deg) scale(${activeClip.flipH ? -1 : 1}, ${
                              activeClip.flipV ? -1 : 1
                            })`
                          : undefined,
                    }}
                    className="max-h-[46vh] max-w-full rounded-lg cursor-pointer"
                  />
                ) : activeClip.kind === "image" ? (
                  <img
                    src={convertFileSrc(activeClip.path)}
                    alt={activeClip.fileName ?? "Photo"}
                    style={{
                      filter: activePreviewCss === "none" ? undefined : activePreviewCss,
                    }}
                    className="max-h-[46vh] max-w-full rounded-lg object-contain"
                  />
                ) : (
                  <div
                    className="flex h-[38vh] w-[62vh] flex-col items-center justify-center rounded-lg px-8 text-center"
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

                {/* Active Timed Text Overlays */}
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

                {cropMode && activeClip && (
                  <InteractiveCropOverlay
                    crop={activeClip.crop ?? { x: 0.1, y: 0.1, width: 0.8, height: 0.8 }}
                    onChange={(nextCrop: NormalizedCrop) =>
                      updateClip(activeClip.id, { crop: nextCrop })
                    }
                    mediaWidth={width}
                    mediaHeight={height}
                    aspectLock="free"
                    sizeLocked={false}
                    guideMode="thirds"
                    evenAlign={true}
                  />
                )}
              </div>
            )}
          </div>

          {/* Transport Bar */}
          <div className="flex items-center justify-between border-t border-zinc-800 bg-zinc-900/90 px-4 py-2">
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={togglePlay}
                disabled={clips.length === 0}
                className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-600 text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
              >
                {isPlaying ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4 ml-0.5" />}
              </button>
              <span className="font-mono text-xs text-zinc-300">
                {formatDuration(timelinePlayhead)} / {formatDuration(clipOffsets.total)}
              </span>
            </div>

            <div className="flex items-center gap-1.5">
              {activeClip?.kind === "video" && (
                <>
                  <button
                    type="button"
                    onClick={handleSplitActiveClip}
                    className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                    title="Split selected video clip at current playhead"
                  >
                    <Scissors className="h-3.5 w-3.5 text-amber-400" />
                    Split
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleExtractSoundFromClip(activeClip)}
                    className="inline-flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                    title="Extract audio to Track A1 so you can trim video & sound independently"
                  >
                    <Music className="h-3.5 w-3.5 text-emerald-400" />
                    Extract Sound
                  </button>
                </>
              )}
              {activeClip && activeClip.kind !== "title_card" && (
                <button
                  type="button"
                  onClick={() => setCropMode((v) => !v)}
                  className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium cursor-pointer ${
                    cropMode || activeClip.crop
                      ? "border-indigo-500 bg-indigo-600 text-white"
                      : "border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
                  }`}
                >
                  <Crop className="h-3.5 w-3.5" />
                  {cropMode ? "Done Crop" : activeClip.crop ? "Edit Crop" : "Crop Clip"}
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
                    onClick={() =>
                      setTransitions((prev) =>
                        prev.map(() => ({
                          kind: selectedTransition.kind,
                          durationSecs: selectedTransition.durationSecs,
                        }))
                      )
                    }
                    className="rounded border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  >
                    Apply All
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      const pool = top10Transitions.length > 0 ? top10Transitions : transitionCatalog;
                      if (pool.length === 0) return;
                      setTransitions((prev) =>
                        prev.map((t) => ({
                          ...t,
                          kind: pool[Math.floor(Math.random() * pool.length)].id,
                        }))
                      );
                    }}
                    className="inline-flex items-center gap-1 rounded border border-zinc-700 bg-zinc-800 px-2 py-0.5 text-[10px] text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                    title="Randomize all cuts from Top 10 transitions"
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

              {/* Featured Top 10 World-Class Transitions */}
              <div className="space-y-1.5">
                <div className="flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider text-amber-400">
                  <span>Top 10 World-Class Transitions</span>
                  <button
                    type="button"
                    onClick={() =>
                      setTransitions((prev) =>
                        prev.map((t, i) =>
                          i === selection.index ? { ...t, kind: "none" } : t
                        )
                      )
                    }
                    className="text-zinc-400 hover:text-zinc-200 normal-case"
                  >
                    Hard Cut
                  </button>
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  {top10Transitions.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() =>
                        setTransitions((prev) =>
                          prev.map((tr, i) =>
                            i === selection.index ? { ...tr, kind: t.id } : tr
                          )
                        )
                      }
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

              {/* Search All 46 Transitions */}
              <div className="space-y-1.5 pt-2 border-t border-zinc-800">
                <input
                  type="text"
                  value={transitionSearch}
                  onChange={(e) => setTransitionSearch(e.target.value)}
                  placeholder={`Search all ${transitionCatalog.length} transitions...`}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500"
                />
                <div className="max-h-52 overflow-y-auto space-y-1 pr-1">
                  {filteredTransitions.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() =>
                        setTransitions((prev) =>
                          prev.map((tr, i) =>
                            i === selection.index ? { ...tr, kind: t.id } : tr
                          )
                        )
                      }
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
                    setAudioTracks((prev) => prev.filter((a) => a.id !== selectedAudio.id));
                    setSelection(null);
                  }}
                  className="text-red-400 hover:text-red-300 cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
              <div className="truncate text-xs font-medium text-zinc-200">{selectedAudio.label}</div>
              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-zinc-400">
                  Timeline Start Offset ({selectedAudio.startAtSecs.toFixed(1)}s)
                </span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(10, clipOffsets.total)}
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
                  Audio Trim In ({selectedAudio.trimInSecs.toFixed(1)}s)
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
                  Audio Trim Out ({selectedAudio.trimOutSecs.toFixed(1)}s)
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
                {selectedClip.crop && (
                  <button
                    type="button"
                    onClick={() => updateClip(selectedClip.id, { crop: null })}
                    className="text-[10px] text-amber-400 hover:underline"
                  >
                    Clear Crop
                  </button>
                )}
              </div>

              {selectedClip.kind === "video" ? (
                <>
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="text-emerald-400">
                      Trim In ({selectedClip.inSecs.toFixed(1)}s)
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
                      Trim Out ({(selectedClip.outSecs || selectedClip.sourceDurationSecs || 5).toFixed(1)}s)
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
                      onClick={() => void handleExtractSoundFromClip(selectedClip)}
                      className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] text-emerald-300 hover:bg-emerald-500/25 cursor-pointer"
                    >
                      <Music className="h-3.5 w-3.5" />
                      Extract Sound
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
                      <span className="text-zinc-400">Ken Burns Motion</span>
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

              {/* Color Grading */}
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
              Click a clip, transition diamond, or audio track on the timeline below to inspect and edit it.
            </div>
          )}
        </div>
      </div>

      {/* Bottom Multi-Track Visual Timeline */}
      <div className="h-56 shrink-0 border-t border-zinc-800 bg-zinc-950 flex flex-col">
        {/* Track Toolbar */}
        <div className="flex items-center justify-between border-b border-zinc-800 px-4 py-1.5 bg-zinc-900/60">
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
              + Timed Caption
            </button>
          </div>
          <span className="text-[10px] text-zinc-500">
            Click any ◇ diamond between clips to choose from Top 10 or all {transitionCatalog.length} transitions
          </span>
        </div>

        {/* Tracks Area */}
        <div className="flex-1 overflow-x-auto overflow-y-auto p-3 space-y-2">
          {/* V1 Main Video Track */}
          <div className="flex items-center gap-1.5 min-h-[76px]">
            <span className="w-8 shrink-0 text-[10px] font-bold text-indigo-400">V1</span>
            {clips.length === 0 ? (
              <div className="text-xs text-zinc-600 italic">No clips on timeline yet...</div>
            ) : (
              clips.map((c, idx) => {
                const isSel = selection?.type === "clip" && selection.id === c.id;
                const isAct = activeClipIdx === idx;
                const tr = idx < transitions.length ? transitions[idx] : null;
                const trSelected =
                  selection?.type === "transition" && selection.index === idx;
                return (
                  <div key={c.id} className="flex items-center gap-1.5 shrink-0">
                    <div
                      onClick={() => {
                        setActiveClipIdx(idx);
                        setClipLocalTime(0);
                        setSelection({ type: "clip", id: c.id });
                      }}
                      className={`group relative w-44 h-[72px] rounded-xl border overflow-hidden cursor-pointer transition ${
                        isSel
                          ? "border-indigo-400 ring-2 ring-indigo-500/40"
                          : isAct
                          ? "border-indigo-500/60"
                          : "border-zinc-800 hover:border-zinc-600"
                      } bg-zinc-900`}
                    >
                      {c.filmstripUrl ? (
                        <img
                          src={c.filmstripUrl}
                          alt=""
                          className="absolute inset-0 h-full w-full object-cover opacity-55"
                        />
                      ) : null}
                      <div className="relative z-10 flex h-full flex-col justify-between p-2 bg-gradient-to-t from-black/85 via-black/30 to-black/60">
                        <div className="flex items-center justify-between gap-1">
                          <span className="truncate text-[11px] font-semibold text-white">
                            {c.kind === "title_card" ? c.titleText || "Title" : c.fileName || "Clip"}
                          </span>
                          <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition">
                            {idx > 0 && (
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  moveClip(idx, -1);
                                }}
                                className="rounded bg-black/70 p-0.5 text-zinc-300 hover:text-white"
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
                                className="rounded bg-black/70 p-0.5 text-zinc-300 hover:text-white"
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
                              className="rounded bg-black/70 p-0.5 text-red-400 hover:text-red-300"
                            >
                              <Trash2 className="h-3 w-3" />
                            </button>
                          </div>
                        </div>
                        <div className="flex items-center justify-between text-[10px] text-zinc-300">
                          <span>{effectiveClipDuration(c).toFixed(1)}s</span>
                          <div className="flex items-center gap-1">
                            {c.crop && <span className="rounded bg-indigo-500/40 px-1 text-[9px]">CROP</span>}
                            {c.muted && <VolumeX className="h-3 w-3 text-red-400" />}
                          </div>
                        </div>
                      </div>
                    </div>

                    {/* Transition Diamond Button between clip idx and idx+1 */}
                    {tr && (
                      <button
                        type="button"
                        onClick={() => setSelection({ type: "transition", index: idx })}
                        title={`Transition: ${tr.kind} (${tr.durationSecs.toFixed(2)}s)`}
                        className={`flex h-9 w-9 shrink-0 flex-col items-center justify-center rounded-lg border text-[9px] font-bold transition cursor-pointer ${
                          trSelected
                            ? "border-violet-400 bg-violet-600 text-white shadow-lg"
                            : tr.kind === "none"
                            ? "border-zinc-800 bg-zinc-900 text-zinc-500 hover:border-zinc-600"
                            : "border-violet-500/40 bg-violet-500/15 text-violet-300 hover:bg-violet-500/25"
                        }`}
                      >
                        <span>◇</span>
                        <span className="truncate max-w-[32px] leading-none">
                          {tr.kind === "none" ? "Cut" : tr.kind.slice(0, 4)}
                        </span>
                      </button>
                    )}
                  </div>
                );
              })
            )}
          </div>

          {/* A1 Independent Extracted Sound / Music Track */}
          {audioTracks.length > 0 && (
            <div className="flex items-center gap-1.5">
              <span className="w-8 shrink-0 text-[10px] font-bold text-emerald-400">A1</span>
              {audioTracks.map((at) => {
                const isSel = selection?.type === "audio" && selection.id === at.id;
                return (
                  <button
                    key={at.id}
                    type="button"
                    onClick={() => setSelection({ type: "audio", id: at.id })}
                    className={`flex items-center gap-2 rounded-lg border px-3 py-1.5 text-left text-[11px] cursor-pointer ${
                      isSel
                        ? "border-emerald-400 bg-emerald-500/20 text-emerald-200"
                        : "border-emerald-500/30 bg-emerald-500/10 text-emerald-300 hover:bg-emerald-500/15"
                    }`}
                  >
                    <Music className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate max-w-[160px] font-medium">{at.label}</span>
                    <span className="text-[10px] opacity-75">
                      @{at.startAtSecs.toFixed(1)}s ({at.trimInSecs.toFixed(1)}s..{at.trimOutSecs.toFixed(1)}s)
                    </span>
                  </button>
                );
              })}
            </div>
          )}

          {/* T1 Timed Text Overlays Track */}
          {overlays.length > 0 && (
            <div className="flex items-center gap-1.5">
              <span className="w-8 shrink-0 text-[10px] font-bold text-amber-400">T1</span>
              {overlays.map((ov) => (
                <div
                  key={ov.id}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1 text-[11px] text-amber-200"
                >
                  <Type className="h-3 w-3" />
                  <span className="truncate max-w-[140px]">{ov.text}</span>
                  <span className="text-[10px] opacity-70">
                    {ov.startSecs}s..{ov.endSecs}s
                  </span>
                  <button
                    type="button"
                    onClick={() => setOverlays((prev) => prev.filter((o) => o.id !== ov.id))}
                    className="text-amber-400 hover:text-red-400 cursor-pointer"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
