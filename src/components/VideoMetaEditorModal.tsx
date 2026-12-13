import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  BookOpen,
  Check,
  Copy,
  Download,
  Film,
  FolderPlus,
  Loader2,
  RefreshCw,
  Save,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import {
  BatchVideoMetaResult,
  CustomMetadataTag,
  DigitalSourceType,
  FieldPatch,
  VideoChapter,
  VideoMetaInfo,
  VideoMetaPatch,
  formatBytes,
  formatDuration,
} from "../types";
import { CustomTagsEditor } from "./CustomTagsEditor";

interface VideoMetaEditorModalProps {
  paths: string[];
  initialSelectedPath?: string | null;
  onClose: () => void;
  onStatus?: (msg: string) => void;
}

type ModalTab = "details" | "ai" | "chapters";

type EditableStringKey =
  | "title"
  | "artist"
  | "album"
  | "date"
  | "genre"
  | "comment"
  | "description"
  | "copyright"
  | "aiGenerator"
  | "aiModel"
  | "aiPrompt";

type DraftState = {
  strings: Record<EditableStringKey, FieldPatch<string>>;
  digitalSourceType: FieldPatch<DigitalSourceType>;
  chapters: FieldPatch<VideoChapter[]>;
  customTags: FieldPatch<CustomMetadataTag[]>;
};

const EMPTY_DRAFT = (): DraftState => ({
  strings: {
    title: { op: "keep" },
    artist: { op: "keep" },
    album: { op: "keep" },
    date: { op: "keep" },
    genre: { op: "keep" },
    comment: { op: "keep" },
    description: { op: "keep" },
    copyright: { op: "keep" },
    aiGenerator: { op: "keep" },
    aiModel: { op: "keep" },
    aiPrompt: { op: "keep" },
  },
  digitalSourceType: { op: "keep" },
  chapters: { op: "keep" },
  customTags: { op: "keep" },
});

const DIGITAL_SOURCE_OPTIONS: { value: DigitalSourceType; label: string }[] = [
  { value: "unspecified", label: "Unspecified" },
  { value: "digital_capture", label: "Camera / Real Footage (digitalCapture)" },
  { value: "trained_algorithmic_media", label: "AI Generated Video (trainedAlgorithmicMedia)" },
  {
    value: "composite_with_trained_algorithmic_media",
    label: "AI Edited / VFX Composite (compositeWithTrainedAlgorithmicMedia)",
  },
  { value: "algorithmic_media", label: "Algorithmic / Procedural (algorithmicMedia)" },
  { value: "digital_art", label: "3D / Motion Graphics (digitalArt)" },
];

function parseYouTubeChaptersClient(text: string, durationSecs: number): VideoChapter[] {
  const raw: { start: number; title: string }[] = [];
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const match = trimmed.match(/^(\d{1,2}:\d{2}(?::\d{2})?)\s*[-:|]?\s*(.*)$/);
    if (!match) continue;
    const parts = match[1].split(":").map((n) => Number(n));
    let secs = 0;
    if (parts.length === 2) secs = parts[0] * 60 + parts[1];
    else if (parts.length === 3) secs = parts[0] * 3600 + parts[1] * 60 + parts[2];
    else continue;
    raw.push({ start: secs, title: match[2].trim() || `Chapter ${raw.length + 1}` });
  }
  raw.sort((a, b) => a.start - b.start);
  return raw.map((r, i) => ({
    startSecs: Math.max(0, r.start),
    endSecs:
      i + 1 < raw.length
        ? Math.max(r.start + 0.1, raw[i + 1].start)
        : Math.max(durationSecs, r.start + 1),
    title: r.title,
  }));
}

function formatChaptersText(chapters: VideoChapter[]): string {
  const useHours = chapters.some((c) => c.startSecs >= 3600);
  return chapters
    .map((c) => {
      const total = Math.max(0, Math.floor(c.startSecs));
      const h = Math.floor(total / 3600);
      const m = Math.floor((total % 3600) / 60);
      const s = total % 60;
      const ts = useHours
        ? `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`
        : `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
      return `${ts} ${c.title}`;
    })
    .join("\n");
}

function sharedString(
  selected: VideoMetaInfo[],
  key: EditableStringKey
): { mixed: boolean; value: string } {
  if (selected.length === 0) return { mixed: false, value: "" };
  const first = selected[0][key] ?? "";
  for (let i = 1; i < selected.length; i++) {
    if ((selected[i][key] ?? "") !== first) return { mixed: true, value: "" };
  }
  return { mixed: false, value: first };
}

function sharedSourceType(
  selected: VideoMetaInfo[]
): { mixed: boolean; value: DigitalSourceType } {
  if (selected.length === 0) return { mixed: false, value: "unspecified" };
  const first = selected[0].digitalSourceType;
  for (let i = 1; i < selected.length; i++) {
    if (selected[i].digitalSourceType !== first) return { mixed: true, value: "unspecified" };
  }
  return { mixed: false, value: first };
}

export function VideoMetaEditorModal({
  paths,
  initialSelectedPath = null,
  onClose,
  onStatus,
}: VideoMetaEditorModalProps) {
  const [orderedPaths, setOrderedPaths] = useState<string[]>(paths);
  const [videos, setVideos] = useState<VideoMetaInfo[]>([]);
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(() => {
    if (initialSelectedPath && paths.includes(initialSelectedPath)) {
      return new Set([initialSelectedPath]);
    }
    return new Set(paths);
  });
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [tab, setTab] = useState<ModalTab>("details");
  const [draft, setDraft] = useState<DraftState>(EMPTY_DRAFT);
  const [chaptersText, setChaptersText] = useState("");

  const loadMeta = useCallback(async (targetPaths: string[]) => {
    setLoading(true);
    setError(null);
    if (targetPaths.length === 0) {
      setVideos([]);
      setDraft(EMPTY_DRAFT());
      setChaptersText("");
      setLoading(false);
      return;
    }
    try {
      const list = await invoke<VideoMetaInfo[]>("read_video_meta_batch", {
        paths: targetPaths,
      });
      setVideos(list);
      setDraft(EMPTY_DRAFT());
    } catch (err) {
      setError(`Failed to read video metadata: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadMeta(orderedPaths);
  }, [orderedPaths, loadMeta]);

  const selectedVideos = useMemo(
    () => videos.filter((v) => selectedPaths.has(v.path)),
    [videos, selectedPaths]
  );

  useEffect(() => {
    if (selectedVideos.length === 1) {
      setChaptersText(formatChaptersText(selectedVideos[0].chapters));
    } else if (selectedVideos.length === 0) {
      setChaptersText("");
    }
  }, [selectedVideos]);

  const targetPaths = useMemo(
    () => selectedVideos.map((v) => v.path),
    [selectedVideos]
  );

  const handleAddFiles = async () => {
    const picked = await open({
      title: "Add Videos to Metadata & Chapters Editor",
      multiple: true,
      filters: [{ name: "Videos", extensions: ["mp4", "mov", "mkv", "webm", "m4v"] }],
    });
    if (!picked) return;
    const newPaths = Array.isArray(picked) ? picked : [picked];
    if (newPaths.length === 0) return;
    setOrderedPaths((prev) => {
      const merged = [...prev];
      for (const p of newPaths) {
        if (!merged.includes(p)) merged.push(p);
      }
      return merged;
    });
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      for (const p of newPaths) next.add(p);
      return next;
    });
  };

  const toggleSelect = (path: string, exclusive: boolean) => {
    setDraft(EMPTY_DRAFT());
    setSelectedPaths((prev) => {
      if (exclusive) return new Set([path]);
      const next = new Set(prev);
      if (next.has(path)) {
        if (next.size > 1) next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  };

  const hasDirtyChanges = useMemo(() => {
    return (
      Object.values(draft.strings).some((p) => p.op !== "keep") ||
      draft.digitalSourceType.op !== "keep" ||
      draft.chapters.op !== "keep" ||
      draft.customTags.op !== "keep"
    );
  }, [draft]);

  const setStringField = (key: EditableStringKey, value: string) => {
    setDraft((prev) => ({
      ...prev,
      strings: {
        ...prev.strings,
        [key]: value === "" ? { op: "clear" } : { op: "set", value },
      },
    }));
  };

  const handleSave = async () => {
    if (targetPaths.length === 0) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const patch: VideoMetaPatch = {
        ...draft.strings,
        digitalSourceType: draft.digitalSourceType,
        chapters: draft.chapters,
        customTags: draft.customTags,
      };
      const res = await invoke<BatchVideoMetaResult>("write_video_meta_batch", {
        paths: targetPaths,
        patch,
      });
      const msg =
        res.failed.length === 0
          ? `Losslessly updated metadata on ${res.updated} video${res.updated === 1 ? "" : "s"}`
          : `Updated ${res.updated}, failed ${res.failed.length}: ${res.failed[0][1]}`;
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`Save failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleStripAll = async () => {
    if (targetPaths.length === 0) return;
    const ok = window.confirm(
      `Losslessly strip ALL metadata tags and chapter markers from ${targetPaths.length} video${targetPaths.length === 1 ? "" : "s"}? Video/audio streams are copied untouched.`
    );
    if (!ok) return;
    setBusy(true);
    setError(null);
    try {
      const res = await invoke<BatchVideoMetaResult>("strip_video_meta_batch", {
        paths: targetPaths,
      });
      const msg = `Stripped all metadata & chapters from ${res.updated} video${res.updated === 1 ? "" : "s"}`;
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`Strip failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleExportCsv = async () => {
    const exportPaths = targetPaths.length > 0 ? targetPaths : orderedPaths;
    if (exportPaths.length === 0) return;
    const dest = await save({
      title: "Export Video Metadata to CSV",
      defaultPath: "wandel_video_metadata.csv",
      filters: [{ name: "CSV Spreadsheet", extensions: ["csv"] }],
    });
    if (!dest) return;
    setBusy(true);
    try {
      const [count, bytes] = await invoke<[number, number]>("export_video_meta_csv", {
        paths: exportPaths,
        outputPath: dest,
      });
      const msg = `Exported ${count} video row${count === 1 ? "" : "s"} to CSV (${(bytes / 1024).toFixed(1)} KB)`;
      setNotice(msg);
      onStatus?.(msg);
    } catch (err) {
      setError(`CSV export failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleImportCsv = async () => {
    const picked = await open({
      title: "Import Edited Video Metadata CSV",
      multiple: false,
      filters: [{ name: "CSV Spreadsheet", extensions: ["csv"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setBusy(true);
    try {
      const res = await invoke<BatchVideoMetaResult>("import_video_meta_csv", {
        csvPath: picked,
      });
      const msg = `Imported CSV metadata into ${res.updated} video${res.updated === 1 ? "" : "s"}`;
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`CSV import failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const renderStringInput = (
    key: EditableStringKey,
    label: string,
    placeholder: string,
    multiline = false
  ) => {
    const shared = sharedString(selectedVideos, key);
    const patch = draft.strings[key];
    const val =
      patch.op === "set"
        ? patch.value
        : patch.op === "clear"
        ? ""
        : shared.mixed
        ? ""
        : shared.value;
    const isModified = patch.op !== "keep";
    const ph =
      patch.op === "clear"
        ? "(Will be cleared)"
        : shared.mixed && patch.op === "keep"
        ? "<Multiple Values>"
        : placeholder;

    return (
      <div className="flex flex-col gap-1">
        <div className="flex items-center justify-between">
          <label className="text-[11px] font-medium text-zinc-400">
            {label}
            {isModified && (
              <span className="ml-1.5 text-[10px] text-indigo-400 font-semibold">edited</span>
            )}
          </label>
          {isModified && (
            <button
              type="button"
              onClick={() =>
                setDraft((prev) => ({
                  ...prev,
                  strings: { ...prev.strings, [key]: { op: "keep" } },
                }))
              }
              className="text-[10px] text-zinc-500 hover:text-zinc-300"
            >
              Revert
            </button>
          )}
        </div>
        {multiline ? (
          <textarea
            rows={3}
            value={val}
            onChange={(e) => setStringField(key, e.target.value)}
            placeholder={ph}
            className="w-full rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
          />
        ) : (
          <input
            type="text"
            value={val}
            onChange={(e) => setStringField(key, e.target.value)}
            placeholder={ph}
            className="w-full rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
          />
        )}
      </div>
    );
  };

  const dstShared = sharedSourceType(selectedVideos);
  const currentDst: DigitalSourceType | "__mixed__" =
    draft.digitalSourceType.op === "set"
      ? draft.digitalSourceType.value
      : draft.digitalSourceType.op === "clear"
      ? "unspecified"
      : dstShared.mixed
      ? "__mixed__"
      : dstShared.value;

  const parsedPreviewChapters = useMemo(() => {
    const dur = selectedVideos[0]?.durationSecs ?? 60;
    return parseYouTubeChaptersClient(chaptersText, dur);
  }, [chaptersText, selectedVideos]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4">
      <div className="w-full max-w-5xl max-h-[88vh] flex flex-col rounded-2xl border border-zinc-800 bg-zinc-950 text-zinc-100 shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-zinc-800 px-5 py-3.5 bg-zinc-900/60">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-sky-500/15 text-sky-400">
              <Film className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Video Metadata, AI Provenance & Chapters Studio
              </h2>
              <p className="text-[11px] text-zinc-400">
                Lossless container tags & clickable chapter markers for MP4, MOV, MKV & WebM (zero re-encoding)
              </p>
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={busy || orderedPaths.length === 0}
              onClick={handleExportCsv}
              className="flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1.5 text-[11px] text-zinc-200 hover:bg-zinc-700 disabled:opacity-40"
            >
              <Download className="w-3.5 h-3.5" />
              Export CSV
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleImportCsv}
              className="flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1.5 text-[11px] text-zinc-200 hover:bg-zinc-700 disabled:opacity-40"
            >
              <Upload className="w-3.5 h-3.5" />
              Import CSV
            </button>
            <button
              type="button"
              onClick={() => void loadMeta(orderedPaths)}
              disabled={loading || busy}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
            >
              <RefreshCw className={`w-4 h-4 ${loading ? "animate-spin" : ""}`} />
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Body */}
        <div className="flex flex-1 min-h-0 overflow-hidden">
          {/* Left Pane */}
          <div className="w-72 shrink-0 border-r border-zinc-800 flex flex-col bg-zinc-950/80">
            <div className="flex items-center justify-between px-3 py-2 border-b border-zinc-800/80">
              <span className="text-[11px] font-medium text-zinc-400">
                {selectedVideos.length} / {videos.length} selected
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={handleAddFiles}
                  className="flex items-center gap-1 rounded-md border border-indigo-500/40 bg-indigo-500/15 px-2 py-0.5 text-[11px] font-medium text-indigo-300 hover:bg-indigo-500/25"
                >
                  <FolderPlus className="w-3 h-3" />
                  Add
                </button>
                {videos.length > 1 && (
                  <button
                    type="button"
                    onClick={() => {
                      setDraft(EMPTY_DRAFT());
                      setSelectedPaths(new Set(videos.map((v) => v.path)));
                    }}
                    className="text-[11px] text-zinc-400 hover:text-zinc-200"
                  >
                    All
                  </button>
                )}
              </div>
            </div>

            <div className="flex-1 overflow-y-auto divide-y divide-zinc-800/60">
              {loading ? (
                <div className="flex items-center justify-center gap-2 py-12 text-xs text-zinc-400">
                  <Loader2 className="w-4 h-4 animate-spin" />
                  Reading videos...
                </div>
              ) : videos.length === 0 ? (
                <div className="flex flex-col items-center justify-center gap-2.5 p-6 text-center">
                  <Film className="w-8 h-8 text-zinc-600" />
                  <p className="text-xs text-zinc-400">
                    Add MP4, MOV, MKV, or WebM videos to edit metadata, AI provenance, and chapter markers.
                  </p>
                  <button
                    type="button"
                    onClick={handleAddFiles}
                    className="rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
                  >
                    Add Videos...
                  </button>
                </div>
              ) : (
                videos.map((v) => {
                  const isSel = selectedPaths.has(v.path);
                  const isAi =
                    v.digitalSourceType === "trained_algorithmic_media" ||
                    v.digitalSourceType === "composite_with_trained_algorithmic_media";
                  return (
                    <div
                      key={v.path}
                      onClick={(e) => toggleSelect(v.path, !e.metaKey && !e.ctrlKey)}
                      className={`px-3 py-2.5 cursor-pointer transition-colors ${
                        isSel
                          ? "bg-indigo-500/15 border-l-2 border-indigo-400"
                          : "hover:bg-zinc-900/80 border-l-2 border-transparent"
                      }`}
                    >
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            toggleSelect(v.path, false);
                          }}
                          className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border ${
                            isSel
                              ? "border-indigo-400 bg-indigo-500 text-white"
                              : "border-zinc-600 bg-zinc-900"
                          }`}
                        >
                          {isSel && <Check className="w-3 h-3" />}
                        </button>
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-medium text-zinc-200">
                            {v.fileName}
                          </div>
                          <div className="flex items-center gap-1.5 text-[10px] text-zinc-500 mt-0.5">
                            <span>{v.format}</span>
                            <span>{formatDuration(v.durationSecs)}</span>
                            <span>{formatBytes(v.sizeBytes)}</span>
                          </div>
                        </div>
                      </div>
                      <div className="flex flex-wrap items-center gap-1 mt-1.5 pl-6">
                        {isAi && (
                          <span className="inline-flex items-center gap-0.5 rounded bg-violet-500/20 border border-violet-500/40 px-1.5 py-0.5 text-[9px] font-semibold text-violet-300">
                            <Sparkles className="w-2.5 h-2.5" />
                            AI
                          </span>
                        )}
                        {v.chapters.length > 0 && (
                          <span className="rounded bg-sky-500/15 border border-sky-500/30 px-1.5 py-0.5 text-[9px] font-medium text-sky-300">
                            {v.chapters.length} ch
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Pane */}
          <div className="flex-1 flex flex-col min-w-0 overflow-hidden">
            <div className="flex items-center justify-between border-b border-zinc-800 px-5 pt-2.5 bg-zinc-900/30">
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => setTab("details")}
                  className={`px-3 py-2 text-xs font-medium border-b-2 transition-colors ${
                    tab === "details"
                      ? "border-indigo-400 text-indigo-300"
                      : "border-transparent text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  Details & Copyright
                </button>
                <button
                  type="button"
                  onClick={() => setTab("ai")}
                  className={`flex items-center gap-1.5 px-3 py-2 text-xs font-medium border-b-2 transition-colors ${
                    tab === "ai"
                      ? "border-violet-400 text-violet-300"
                      : "border-transparent text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  AI Provenance
                </button>
                <button
                  type="button"
                  onClick={() => setTab("chapters")}
                  className={`flex items-center gap-1.5 px-3 py-2 text-xs font-medium border-b-2 transition-colors ${
                    tab === "chapters"
                      ? "border-sky-400 text-sky-300"
                      : "border-transparent text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  <BookOpen className="w-3.5 h-3.5" />
                  Chapters (YouTube)
                </button>
              </div>
            </div>

            {error && (
              <div className="mx-5 mt-3 rounded-lg border border-red-500/40 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {error}
              </div>
            )}
            {notice && (
              <div className="mx-5 mt-3 rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
                {notice}
              </div>
            )}

            <div className="flex-1 overflow-y-auto p-5 space-y-4">
              {selectedVideos.length === 0 ? (
                <div className="py-16 text-center text-xs text-zinc-500">
                  Select one or more videos on the left to edit metadata or chapters.
                </div>
              ) : tab === "details" ? (
                <>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                    {renderStringInput("title", "Title", "e.g. Product Launch Keynote")}
                    {renderStringInput("artist", "Creator / Director", "e.g. Studio Wandel")}
                    {renderStringInput("album", "Series / Show / Album", "e.g. Season 1")}
                    {renderStringInput("date", "Release Date / Year", "e.g. 2026-12-11")}
                    {renderStringInput("genre", "Genre / Category", "e.g. Documentary")}
                    {renderStringInput("copyright", "Copyright", "e.g. Copyright 2026 Studio")}
                  </div>
                  {renderStringInput("description", "Description / Synopsis", "Video summary...", true)}
                  {renderStringInput("comment", "Comment / Notes", "Internal notes or credits...")}
                  <div className="rounded-xl border border-indigo-500/30 bg-indigo-500/5 p-3.5 space-y-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-semibold text-indigo-300">
                        Wandel Branding &amp; Custom Container Tags
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          setDraft((prev) => ({
                            ...prev,
                            strings: {
                              ...prev.strings,
                              artist: { op: "set", value: "Wandel" },
                              copyright: { op: "set", value: "© Wandel" },
                              comment: { op: "set", value: "Created with Wandel" },
                            },
                          }))
                        }
                        className="rounded-lg border border-indigo-500/40 bg-indigo-600/25 px-2.5 py-1 text-[10px] font-semibold text-indigo-200 hover:bg-indigo-600/40 cursor-pointer"
                      >
                        Stamp Wandel Branding
                      </button>
                    </div>
                    <CustomTagsEditor
                      tags={
                        draft.customTags.op === "set"
                          ? draft.customTags.value
                          : draft.customTags.op === "clear"
                          ? []
                          : selectedVideos[0]?.customTags ?? []
                      }
                      onChange={(next) =>
                        setDraft((prev) => ({
                          ...prev,
                          customTags: next.length === 0 ? { op: "clear" } : { op: "set", value: next },
                        }))
                      }
                    />
                  </div>
                </>
              ) : tab === "ai" ? (
                <>
                  <div className="rounded-xl border border-violet-500/30 bg-violet-500/10 p-3.5 space-y-2">
                    <div className="flex items-center gap-2 text-xs font-semibold text-violet-200">
                      <Sparkles className="w-4 h-4 text-violet-400" />
                      AI Video Content Disclosure (DigitalSourceType)
                    </div>
                    <select
                      value={currentDst}
                      onChange={(e) => {
                        const v = e.target.value;
                        if (v === "__mixed__") return;
                        setDraft((prev) => ({
                          ...prev,
                          digitalSourceType: { op: "set", value: v as DigitalSourceType },
                        }));
                      }}
                      className="w-full rounded-lg border border-violet-500/40 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-violet-400 focus:outline-none"
                    >
                      {currentDst === "__mixed__" && (
                        <option value="__mixed__">&lt;Multiple Values&gt;</option>
                      )}
                      {DIGITAL_SOURCE_OPTIONS.map((opt) => (
                        <option key={opt.value} value={opt.value}>
                          {opt.label}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                    {renderStringInput("aiGenerator", "AI Generator Tool", "e.g. Veo, Sora, Runway")}
                    {renderStringInput("aiModel", "AI Model / Version", "e.g. Veo 3, Gen-4")}
                  </div>
                  {renderStringInput("aiPrompt", "AI Generation Prompt", "Store or clear video prompt...", true)}
                </>
              ) : (
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <p className="text-xs text-zinc-400">
                      Paste YouTube-style timestamps (one per line: <code className="text-sky-300">00:00 Intro</code>) to embed native clickable chapters into MP4/MKV/MOV.
                    </p>
                    <button
                      type="button"
                      onClick={() => {
                        void navigator.clipboard.writeText(chaptersText);
                        setNotice("Copied YouTube chapters to clipboard");
                      }}
                      className="flex items-center gap-1 rounded-md border border-zinc-700 bg-zinc-800 px-2 py-1 text-[11px] text-zinc-300 hover:bg-zinc-700"
                    >
                      <Copy className="w-3 h-3" />
                      Copy YouTube Format
                    </button>
                  </div>
                  <textarea
                    rows={8}
                    value={chaptersText}
                    onChange={(e) => {
                      const next = e.target.value;
                      setChaptersText(next);
                      const dur = selectedVideos[0]?.durationSecs ?? 60;
                      const parsed = parseYouTubeChaptersClient(next, dur);
                      setDraft((prev) => ({
                        ...prev,
                        chapters:
                          parsed.length === 0
                            ? { op: "clear" }
                            : { op: "set", value: parsed },
                      }));
                    }}
                    placeholder={"00:00 Intro\n00:45 Product Demo\n02:15 Key Takeaways"}
                    className="w-full font-mono rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-sky-500 focus:outline-none"
                  />
                  <div className="text-[11px] text-zinc-400">
                    Parsed <span className="text-sky-300 font-semibold">{parsedPreviewChapters.length}</span> chapter marker{parsedPreviewChapters.length === 1 ? "" : "s"} ready to embed losslessly.
                  </div>
                </div>
              )}
            </div>

            {/* Footer */}
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800 px-5 py-3 bg-zinc-900/60">
              <button
                type="button"
                disabled={busy || targetPaths.length === 0}
                onClick={handleStripAll}
                className="flex items-center gap-1.5 rounded-lg border border-red-500/40 bg-red-500/10 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-500/20 disabled:opacity-40"
              >
                <Trash2 className="w-3.5 h-3.5" />
                Strip All Metadata & Chapters
              </button>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={onClose}
                  className="rounded-lg border border-zinc-700 bg-zinc-800 px-3.5 py-1.5 text-xs font-medium text-zinc-300 hover:bg-zinc-700"
                >
                  Close
                </button>
                <button
                  type="button"
                  disabled={busy || targetPaths.length === 0 || !hasDirtyChanges}
                  onClick={handleSave}
                  className="flex items-center gap-1.5 rounded-lg bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
                >
                  {busy ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Save className="w-3.5 h-3.5" />
                  )}
                  Save to {targetPaths.length} Video{targetPaths.length === 1 ? "" : "s"}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
