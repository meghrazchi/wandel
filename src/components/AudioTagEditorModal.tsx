import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  ArrowDown,
  ArrowUp,
  Check,
  Disc3,
  Download,
  FileAudio,
  FolderPlus,
  ImagePlus,
  Loader2,
  Music,
  RefreshCw,
  Save,
  Sparkles,
  Tag,
  Trash2,
  Upload,
  Wand2,
  X,
} from "lucide-react";
import {
  AudioTagInfo,
  AudioTagPatch,
  BatchTagWriteResult,
  CoverPatch,
  CustomMetadataTag,
  FieldPatch,
  RenameFromTagsPreview,
  TagFromFilenamePreview,
  TagTextTransform,
} from "../types";
import { CustomTagsEditor } from "./CustomTagsEditor";

interface AudioTagEditorModalProps {
  paths: string[];
  initialSelectedPath?: string | null;
  onClose: () => void;
  onStatus?: (msg: string) => void;
  onFilesRenamed?: (pairs: [string, string][]) => void;
}

type ModalTab = "tags" | "from_filename" | "rename";

type EditableStringKey =
  | "title"
  | "artist"
  | "album"
  | "albumArtist"
  | "genre"
  | "composer"
  | "comment"
  | "lyrics"
  | "copyright"
  | "encodedBy";

type EditableNumKey =
  | "year"
  | "trackNumber"
  | "trackTotal"
  | "discNumber"
  | "discTotal"
  | "bpm";

type DraftState = {
  strings: Record<EditableStringKey, FieldPatch<string>>;
  nums: Record<EditableNumKey, FieldPatch<number>>;
  customTags: FieldPatch<CustomMetadataTag[]>;
  cover: CoverPatch;
  textTransform: TagTextTransform;
};

const EMPTY_DRAFT = (): DraftState => ({
  strings: {
    title: { op: "keep" },
    artist: { op: "keep" },
    album: { op: "keep" },
    albumArtist: { op: "keep" },
    genre: { op: "keep" },
    composer: { op: "keep" },
    comment: { op: "keep" },
    lyrics: { op: "keep" },
    copyright: { op: "keep" },
    encodedBy: { op: "keep" },
  },
  nums: {
    year: { op: "keep" },
    trackNumber: { op: "keep" },
    trackTotal: { op: "keep" },
    discNumber: { op: "keep" },
    discTotal: { op: "keep" },
    bpm: { op: "keep" },
  },
  customTags: { op: "keep" },
  cover: { op: "keep" },
  textTransform: "none",
});

const FILENAME_PATTERNS = [
  "{track} - {artist} - {title}",
  "{artist} - {title}",
  "{track}. {title}",
  "{album}/{track} - {title}",
];

const RENAME_PATTERNS = [
  "{track:02} - {title}",
  "{artist} - {title}",
  "{disc}-{track:02} {title}",
  "{track:02} - {artist} - {title}",
];

function sharedStringValue(
  selected: AudioTagInfo[],
  key: EditableStringKey
): { mixed: boolean; value: string } {
  if (selected.length === 0) return { mixed: false, value: "" };
  const first = selected[0][key] ?? "";
  for (let i = 1; i < selected.length; i++) {
    if ((selected[i][key] ?? "") !== first) {
      return { mixed: true, value: "" };
    }
  }
  return { mixed: false, value: first };
}

function sharedNumValue(
  selected: AudioTagInfo[],
  key: EditableNumKey
): { mixed: boolean; value: string } {
  if (selected.length === 0) return { mixed: false, value: "" };
  const first = selected[0][key];
  for (let i = 1; i < selected.length; i++) {
    if (selected[i][key] !== first) {
      return { mixed: true, value: "" };
    }
  }
  return { mixed: false, value: first != null ? String(first) : "" };
}

export function AudioTagEditorModal({
  paths,
  initialSelectedPath = null,
  onClose,
  onStatus,
  onFilesRenamed,
}: AudioTagEditorModalProps) {
  const [orderedPaths, setOrderedPaths] = useState<string[]>(paths);
  const [tracks, setTracks] = useState<AudioTagInfo[]>([]);
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(() =>
    initialSelectedPath ? new Set([initialSelectedPath]) : new Set(paths)
  );
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [tab, setTab] = useState<ModalTab>("tags");
  const [draft, setDraft] = useState<DraftState>(EMPTY_DRAFT);
  const [autoNumber, setAutoNumber] = useState(false);
  const [autoStartAt, setAutoStartAt] = useState(1);
  const [feedback, setFeedback] = useState<string | null>(null);

  const [fnPattern, setFnPattern] = useState("{track} - {artist} - {title}");
  const [fnPreviews, setFnPreviews] = useState<TagFromFilenamePreview[]>([]);
  const [renamePattern, setRenamePattern] = useState("{track:02} - {title}");
  const [renamePreviews, setRenamePreviews] = useState<RenameFromTagsPreview[]>(
    []
  );

  const reloadTags = useCallback(async (targetPaths: string[]) => {
    setLoading(true);
    try {
      const infos = await invoke<AudioTagInfo[]>("read_audio_tags_batch", {
        paths: targetPaths,
      });
      // Preserve orderedPaths sequence
      const byPath = new Map(infos.map((info) => [info.path, info]));
      const ordered = targetPaths
        .map((p) => byPath.get(p))
        .filter((x): x is AudioTagInfo => Boolean(x));
      setTracks(ordered);
    } catch (err) {
      setFeedback(`Failed to read tags: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reloadTags(orderedPaths);
  }, [orderedPaths, reloadTags]);

  const selectedTracks = useMemo(
    () => tracks.filter((t) => selectedPaths.has(t.path)),
    [tracks, selectedPaths]
  );

  const activeSelectionPaths = useMemo(
    () => selectedTracks.map((t) => t.path),
    [selectedTracks]
  );

  // Refresh dry-run previews when switching to pattern tabs or editing patterns
  useEffect(() => {
    if (tab === "from_filename" && activeSelectionPaths.length > 0 && fnPattern.trim()) {
      invoke<TagFromFilenamePreview[]>("preview_tags_from_filenames", {
        paths: activeSelectionPaths,
        pattern: fnPattern,
      })
        .then(setFnPreviews)
        .catch(() => setFnPreviews([]));
    }
  }, [tab, activeSelectionPaths, fnPattern]);

  useEffect(() => {
    if (tab === "rename" && activeSelectionPaths.length > 0 && renamePattern.trim()) {
      invoke<RenameFromTagsPreview[]>("preview_rename_from_tags", {
        paths: activeSelectionPaths,
        pattern: renamePattern,
      })
        .then(setRenamePreviews)
        .catch(() => setRenamePreviews([]));
    }
  }, [tab, activeSelectionPaths, renamePattern]);

  const toggleSelect = (p: string) => {
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      if (next.has(p)) next.delete(p);
      else next.add(p);
      return next;
    });
    setDraft(EMPTY_DRAFT());
  };

  const moveTrack = (index: number, delta: number) => {
    const target = index + delta;
    if (target < 0 || target >= orderedPaths.length) return;
    const next = [...orderedPaths];
    const [moved] = next.splice(index, 1);
    next.splice(target, 0, moved);
    setOrderedPaths(next);
  };

  const hasDraftChanges = useMemo(() => {
    if (autoNumber) return true;
    if (draft.textTransform !== "none") return true;
    if (draft.cover.op !== "keep") return true;
    if (draft.customTags.op !== "keep") return true;
    for (const v of Object.values(draft.strings)) {
      if (v.op !== "keep") return true;
    }
    for (const v of Object.values(draft.nums)) {
      if (v.op !== "keep") return true;
    }
    return false;
  }, [draft, autoNumber]);

  const handleSaveTags = async () => {
    if (activeSelectionPaths.length === 0) return;
    setSaving(true);
    setFeedback(null);
    try {
      const patch: AudioTagPatch = {
        ...draft.strings,
        ...draft.nums,
        customTags: draft.customTags,
        cover: draft.cover,
        textTransform: draft.textTransform,
      };
      const res = await invoke<BatchTagWriteResult>("write_audio_tags_batch", {
        paths: activeSelectionPaths,
        patch,
        autoNumber: autoNumber
          ? { startAt: Math.max(1, autoStartAt), setTotal: true }
          : null,
      });
      const msg =
        res.failed.length === 0
          ? `Saved tags losslessly to ${res.updated} track(s).`
          : `Saved ${res.updated} track(s), ${res.failed.length} failed: ${res.failed[0][1]}`;
      setFeedback(msg);
      onStatus?.(msg);
      setDraft(EMPTY_DRAFT());
      setAutoNumber(false);
      await reloadTags(orderedPaths);
    } catch (err) {
      setFeedback(`Save failed: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handlePickAudioFiles = async () => {
    const picked = await open({
      title: "Add Audio Files to Tag Editor",
      multiple: true,
      filters: [
        {
          name: "Audio Files",
          extensions: ["mp3", "flac", "m4a", "mp4", "aac", "ogg", "opus", "wav", "aiff", "aif"],
        },
      ],
    });
    const list = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    if (list.length === 0) return;
    setOrderedPaths((prev) => {
      const existing = new Set(prev);
      const added = list.filter((p) => !existing.has(p));
      return [...prev, ...added];
    });
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      list.forEach((p) => next.add(p));
      return next;
    });
  };

  const handleExportCsv = async () => {
    const targets = activeSelectionPaths.length > 0 ? activeSelectionPaths : orderedPaths;
    if (targets.length === 0) return;
    const dest = await save({
      title: "Export Audio Tags to CSV Spreadsheet",
      defaultPath: "wandel_audio_tags.csv",
      filters: [{ name: "CSV Spreadsheet", extensions: ["csv"] }],
    });
    if (!dest) return;
    try {
      const [count, bytes] = await invoke<[number, number]>("export_audio_tags_csv", {
        paths: targets,
        outputPath: dest,
      });
      const msg = `Exported ${count} track tag(s) to CSV (${(bytes / 1024).toFixed(1)} KB)`;
      setFeedback(msg);
      onStatus?.(msg);
    } catch (err) {
      setFeedback(`CSV export failed: ${String(err)}`);
    }
  };

  const handleImportCsv = async () => {
    const picked = await open({
      title: "Import Edited Audio Tags from CSV",
      multiple: false,
      filters: [{ name: "CSV Spreadsheet", extensions: ["csv"] }],
    });
    if (typeof picked !== "string") return;
    setSaving(true);
    try {
      const res = await invoke<BatchTagWriteResult>("import_audio_tags_csv", {
        csvPath: picked,
      });
      const msg =
        res.failed.length === 0
          ? `Imported CSV tags into ${res.updated} track(s).`
          : `Imported ${res.updated} track(s), ${res.failed.length} failed.`;
      setFeedback(msg);
      onStatus?.(msg);
      await reloadTags(orderedPaths);
    } catch (err) {
      setFeedback(`CSV import failed: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handlePickCover = async () => {
    const picked = await open({
      title: "Choose Album Cover Artwork",
      multiple: false,
      filters: [
        { name: "Images", extensions: ["jpg", "jpeg", "png", "webp"] },
      ],
    });
    if (typeof picked === "string") {
      setDraft((d) => ({ ...d, cover: { op: "set_path", value: picked } }));
    }
  };

  const handleExtractCover = async () => {
    const withCover = selectedTracks.find((t) => t.hasCover);
    if (!withCover) return;
    const ext = withCover.coverMime?.includes("png") ? "png" : "jpg";
    const dest = await save({
      title: "Extract Embedded Cover Art",
      defaultPath: `cover.${ext}`,
      filters: [{ name: "Image", extensions: [ext] }],
    });
    if (!dest) return;
    try {
      const bytes = await invoke<number>("extract_audio_cover", {
        path: withCover.path,
        outputPath: dest,
      });
      const msg = `Extracted cover art (${(bytes / 1024).toFixed(1)} KB)`;
      setFeedback(msg);
      onStatus?.(msg);
    } catch (err) {
      setFeedback(`Extract cover failed: ${String(err)}`);
    }
  };

  const handleStripAll = async () => {
    if (activeSelectionPaths.length === 0) return;
    if (
      !window.confirm(
        `Strip all metadata tags and cover art from ${activeSelectionPaths.length} selected track(s)?`
      )
    ) {
      return;
    }
    setSaving(true);
    try {
      const res = await invoke<BatchTagWriteResult>("strip_audio_tags_batch", {
        paths: activeSelectionPaths,
      });
      const msg = `Stripped tags from ${res.updated} track(s).`;
      setFeedback(msg);
      onStatus?.(msg);
      setDraft(EMPTY_DRAFT());
      await reloadTags(orderedPaths);
    } catch (err) {
      setFeedback(`Strip failed: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handleApplyFromFilename = async () => {
    if (activeSelectionPaths.length === 0 || !fnPattern.trim()) return;
    setSaving(true);
    try {
      const res = await invoke<BatchTagWriteResult>("apply_tags_from_filenames", {
        paths: activeSelectionPaths,
        pattern: fnPattern,
      });
      const msg = `Parsed & saved filename tags to ${res.updated} track(s).`;
      setFeedback(msg);
      onStatus?.(msg);
      await reloadTags(orderedPaths);
    } catch (err) {
      setFeedback(`Tag from filename failed: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handleApplyRename = async () => {
    if (activeSelectionPaths.length === 0 || !renamePattern.trim()) return;
    setSaving(true);
    try {
      const pairs = await invoke<[string, string][]>("apply_rename_from_tags", {
        paths: activeSelectionPaths,
        pattern: renamePattern,
      });
      if (pairs.length > 0) {
        const map = new Map(pairs);
        setOrderedPaths((prev) => prev.map((p) => map.get(p) ?? p));
        setSelectedPaths((prev) => {
          const next = new Set<string>();
          prev.forEach((p) => next.add(map.get(p) ?? p));
          return next;
        });
        onFilesRenamed?.(pairs);
      }
      const msg = `Renamed ${pairs.length} audio file(s) from tags.`;
      setFeedback(msg);
      onStatus?.(msg);
    } catch (err) {
      setFeedback(`Rename failed: ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const renderStringInput = (
    key: EditableStringKey,
    label: string,
    multiline = false
  ) => {
    const shared = sharedStringValue(selectedTracks, key);
    const patch = draft.strings[key];
    const isCleared = patch.op === "clear";
    const isModified = patch.op !== "keep";
    const displayVal =
      patch.op === "set"
        ? patch.value
        : patch.op === "clear"
        ? ""
        : shared.value;
    const placeholder = isCleared
      ? "(will be cleared)"
      : shared.mixed
      ? "<Multiple Values>"
      : "";

    return (
      <div className="space-y-1">
        <div className="flex items-center justify-between text-[11px]">
          <span className="font-medium text-zinc-600 dark:text-zinc-300">
            {label}
            {isModified && (
              <span className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-indigo-500" />
            )}
          </span>
          <button
            type="button"
            onClick={() =>
              setDraft((d) => ({
                ...d,
                strings: {
                  ...d.strings,
                  [key]: isCleared ? { op: "keep" } : { op: "clear" },
                },
              }))
            }
            className="text-[10px] text-zinc-400 hover:text-rose-500 cursor-pointer"
            title={isCleared ? "Undo clear" : "Clear field on selected tracks"}
          >
            {isCleared ? "Undo" : "Clear"}
          </button>
        </div>
        {multiline ? (
          <textarea
            rows={3}
            value={displayVal}
            placeholder={placeholder}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                strings: {
                  ...d.strings,
                  [key]: { op: "set", value: e.target.value },
                },
              }))
            }
            className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs text-zinc-900 placeholder:italic placeholder:text-zinc-400 focus:border-indigo-500 focus:outline-none dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100"
          />
        ) : (
          <input
            type="text"
            value={displayVal}
            placeholder={placeholder}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                strings: {
                  ...d.strings,
                  [key]: { op: "set", value: e.target.value },
                },
              }))
            }
            className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs text-zinc-900 placeholder:italic placeholder:text-zinc-400 focus:border-indigo-500 focus:outline-none dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100"
          />
        )}
      </div>
    );
  };

  const renderNumInput = (key: EditableNumKey, label: string) => {
    const shared = sharedNumValue(selectedTracks, key);
    const patch = draft.nums[key];
    const isCleared = patch.op === "clear";
    const isModified = patch.op !== "keep";
    const displayVal =
      patch.op === "set"
        ? String(patch.value)
        : patch.op === "clear"
        ? ""
        : shared.value;
    const placeholder = isCleared
      ? "(clear)"
      : shared.mixed
      ? "<Multiple>"
      : "";

    return (
      <div className="space-y-1">
        <div className="flex items-center justify-between text-[11px]">
          <span className="font-medium text-zinc-600 dark:text-zinc-300">
            {label}
            {isModified && (
              <span className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-indigo-500" />
            )}
          </span>
          <button
            type="button"
            onClick={() =>
              setDraft((d) => ({
                ...d,
                nums: {
                  ...d.nums,
                  [key]: isCleared ? { op: "keep" } : { op: "clear" },
                },
              }))
            }
            className="text-[10px] text-zinc-400 hover:text-rose-500 cursor-pointer"
          >
            {isCleared ? "Undo" : "Clear"}
          </button>
        </div>
        <input
          type="number"
          min={0}
          value={displayVal}
          placeholder={placeholder}
          onChange={(e) => {
            const raw = e.target.value.trim();
            setDraft((d) => ({
              ...d,
              nums: {
                ...d.nums,
                [key]:
                  raw === ""
                    ? { op: "clear" }
                    : { op: "set", value: Math.max(0, Number.parseInt(raw, 10) || 0) },
              },
            }));
          }}
          className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1.5 text-xs text-zinc-900 placeholder:italic placeholder:text-zinc-400 focus:border-indigo-500 focus:outline-none dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100"
        />
      </div>
    );
  };

  const previewCoverTrack = selectedTracks.find((t) => t.coverDataUrl);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm">
      <div className="flex h-[86vh] w-full max-w-6xl flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-800 dark:bg-zinc-950">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-3.5 dark:border-zinc-800">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-violet-600/15 text-violet-600 dark:text-violet-400">
              <Tag className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                Audio Tag Editor Studio (Lossless Single & Bulk)
              </h2>
              <p className="text-[11px] text-zinc-500">
                MP3 ID3v2, FLAC, M4A/MP4, OGG, Opus, WAV & AIFF (zero audio re-encoding)
              </p>
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={orderedPaths.length === 0}
              onClick={() => void handleExportCsv()}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2 py-1 text-[11px] font-medium text-zinc-600 hover:bg-zinc-100 disabled:opacity-40 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
              title="Export tags to CSV for Excel / Sheets bulk editing"
            >
              <Download className="h-3.5 w-3.5" />
              Export CSV
            </button>
            <button
              type="button"
              onClick={() => void handleImportCsv()}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2 py-1 text-[11px] font-medium text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
              title="Import edited tags from a CSV spreadsheet"
            >
              <Upload className="h-3.5 w-3.5" />
              Import CSV
            </button>
            <button
              type="button"
              onClick={() => void reloadTags(orderedPaths)}
              className="rounded-lg border border-zinc-200 p-1.5 text-zinc-500 hover:bg-zinc-100 dark:border-zinc-800 dark:hover:bg-zinc-900 cursor-pointer"
              title="Reload tags from disk"
            >
              <RefreshCw className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-900 cursor-pointer"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Body Split Pane */}
        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* Left Pane: Track List */}
          <div className="flex w-80 shrink-0 flex-col border-r border-zinc-200 bg-zinc-50/70 dark:border-zinc-800 dark:bg-zinc-900/40">
            <div className="flex items-center justify-between border-b border-zinc-200 px-3 py-2 text-[11px] dark:border-zinc-800">
              <span className="font-semibold text-zinc-700 dark:text-zinc-300">
                Tracks ({selectedPaths.size}/{tracks.length})
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void handlePickAudioFiles()}
                  className="inline-flex items-center gap-1 rounded-md bg-indigo-600/10 px-1.5 py-0.5 font-medium text-indigo-600 hover:bg-indigo-600/20 dark:text-indigo-400 cursor-pointer"
                  title="Add audio files from disk"
                >
                  <FolderPlus className="h-3 w-3" />
                  Add
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSelectedPaths(new Set(tracks.map((t) => t.path)));
                    setDraft(EMPTY_DRAFT());
                  }}
                  className="text-indigo-600 hover:underline dark:text-indigo-400 cursor-pointer"
                >
                  All
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSelectedPaths(new Set());
                    setDraft(EMPTY_DRAFT());
                  }}
                  className="text-zinc-500 hover:underline cursor-pointer"
                >
                  None
                </button>
              </div>
            </div>

            <div className="flex-1 overflow-y-auto p-2 space-y-1">
              {loading ? (
                <div className="flex items-center justify-center py-12 text-xs text-zinc-500 gap-2">
                  <Loader2 className="h-4 w-4 animate-spin" />
                  Reading tags...
                </div>
              ) : (
                tracks.map((tr, idx) => {
                  const checked = selectedPaths.has(tr.path);
                  return (
                    <div
                      key={tr.path}
                      className={`group flex items-center gap-2 rounded-xl border px-2.5 py-2 text-xs transition ${
                        checked
                          ? "border-indigo-500/50 bg-indigo-50/80 dark:border-indigo-500/40 dark:bg-indigo-950/30"
                          : "border-transparent bg-white hover:border-zinc-200 dark:bg-zinc-900 dark:hover:border-zinc-800"
                      }`}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => toggleSelect(tr.path)}
                        className="h-3.5 w-3.5 accent-indigo-600 cursor-pointer"
                      />
                      <button
                        type="button"
                        onClick={() => {
                          setSelectedPaths(new Set([tr.path]));
                          setDraft(EMPTY_DRAFT());
                        }}
                        className="min-w-0 flex-1 text-left cursor-pointer"
                      >
                        <div className="flex items-center gap-1.5">
                          {tr.trackNumber != null && (
                            <span className="rounded bg-zinc-200/80 px-1 py-0.5 font-mono text-[10px] font-semibold text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300">
                              {String(tr.trackNumber).padStart(2, "0")}
                            </span>
                          )}
                          <span className="truncate font-medium text-zinc-900 dark:text-zinc-100">
                            {tr.title || tr.fileName}
                          </span>
                        </div>
                        <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-zinc-500">
                          <span className="truncate">
                            {tr.artist || "Unknown Artist"}
                          </span>
                          <span>·</span>
                          <span className="uppercase">{tr.format}</span>
                          {tr.hasCover && (
                            <Disc3 className="h-3 w-3 shrink-0 text-violet-500" />
                          )}
                        </div>
                      </button>
                      <div className="flex flex-col opacity-0 group-hover:opacity-100">
                        <button
                          type="button"
                          disabled={idx === 0}
                          onClick={() => moveTrack(idx, -1)}
                          className="p-0.5 text-zinc-400 hover:text-zinc-700 disabled:opacity-30 cursor-pointer"
                          title="Move up (Auto-Number order)"
                        >
                          <ArrowUp className="h-3 w-3" />
                        </button>
                        <button
                          type="button"
                          disabled={idx === tracks.length - 1}
                          onClick={() => moveTrack(idx, 1)}
                          className="p-0.5 text-zinc-400 hover:text-zinc-700 disabled:opacity-30 cursor-pointer"
                          title="Move down (Auto-Number order)"
                        >
                          <ArrowDown className="h-3 w-3" />
                        </button>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Pane: Editor Tabs */}
          <div className="flex min-w-0 flex-1 flex-col">
            {/* Tabs */}
            <div className="flex items-center justify-between border-b border-zinc-200 px-5 pt-2.5 dark:border-zinc-800">
              <div className="flex items-center gap-1">
                {(
                  [
                    { id: "tags", label: "Tags & Cover", icon: Tag },
                    { id: "from_filename", label: "Tag from Filename", icon: Wand2 },
                    { id: "rename", label: "Rename from Tags", icon: FileAudio },
                  ] as const
                ).map((t) => {
                  const Icon = t.icon;
                  return (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => setTab(t.id)}
                      className={`flex items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-medium transition cursor-pointer ${
                        tab === t.id
                          ? "border-indigo-600 text-indigo-600 dark:border-indigo-400 dark:text-indigo-400"
                          : "border-transparent text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"
                      }`}
                    >
                      <Icon className="h-3.5 w-3.5" />
                      {t.label}
                    </button>
                  );
                })}
              </div>
              {selectedTracks.length === 1 && (
                <div className="pb-2 text-[10px] text-zinc-500">
                  {selectedTracks[0].format}
                  {selectedTracks[0].bitrateKbps
                    ? ` · ${selectedTracks[0].bitrateKbps} kbps`
                    : ""}
                  {selectedTracks[0].sampleRateHz
                    ? ` · ${(selectedTracks[0].sampleRateHz / 1000).toFixed(1)} kHz`
                    : ""}
                </div>
              )}
            </div>

            {/* Tab Content */}
            <div className="flex-1 overflow-y-auto p-5">
              {selectedTracks.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center text-xs text-zinc-500 gap-2">
                  <Music className="h-8 w-8 text-zinc-300 dark:text-zinc-700" />
                  Select one or more tracks on the left to edit tags.
                </div>
              ) : tab === "tags" ? (
                <div className="space-y-5">
                  {/* Cover Art + Core Fields Row */}
                  <div className="flex flex-col gap-4 sm:flex-row">
                    {/* Cover Art Panel */}
                    <div className="w-40 shrink-0 space-y-2">
                      <div className="flex aspect-square w-full items-center justify-center overflow-hidden rounded-xl border border-zinc-200 bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900">
                        {draft.cover.op === "clear" ? (
                          <span className="px-2 text-center text-[10px] italic text-rose-500">
                            Cover will be removed
                          </span>
                        ) : draft.cover.op === "set_path" ? (
                          <span className="px-2 text-center text-[10px] font-medium text-indigo-600 dark:text-indigo-400">
                            New cover staged
                          </span>
                        ) : previewCoverTrack?.coverDataUrl ? (
                          <img
                            src={previewCoverTrack.coverDataUrl}
                            alt="Album Cover"
                            className="h-full w-full object-cover"
                          />
                        ) : (
                          <Disc3 className="h-10 w-10 text-zinc-300 dark:text-zinc-700" />
                        )}
                      </div>
                      <div className="grid grid-cols-1 gap-1">
                        <button
                          type="button"
                          onClick={() => void handlePickCover()}
                          className="flex items-center justify-center gap-1 rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 cursor-pointer"
                        >
                          <ImagePlus className="h-3 w-3 text-indigo-500" />
                          Set Cover
                        </button>
                        <div className="grid grid-cols-2 gap-1">
                          <button
                            type="button"
                            disabled={!previewCoverTrack}
                            onClick={() => void handleExtractCover()}
                            className="flex items-center justify-center gap-1 rounded-lg border border-zinc-200 bg-white px-1.5 py-1 text-[10px] text-zinc-600 hover:bg-zinc-50 disabled:opacity-40 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300 cursor-pointer"
                            title="Extract cover image to disk"
                          >
                            <Download className="h-3 w-3" />
                            Save
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              setDraft((d) => ({
                                ...d,
                                cover:
                                  d.cover.op === "clear"
                                    ? { op: "keep" }
                                    : { op: "clear" },
                              }))
                            }
                            className="flex items-center justify-center gap-1 rounded-lg border border-zinc-200 bg-white px-1.5 py-1 text-[10px] text-rose-500 hover:bg-rose-50 dark:border-zinc-800 dark:bg-zinc-900 cursor-pointer"
                          >
                            <Trash2 className="h-3 w-3" />
                            {draft.cover.op === "clear" ? "Undo" : "Clear"}
                          </button>
                        </div>
                      </div>
                    </div>

                    {/* Primary Tag Inputs */}
                    <div className="grid flex-1 grid-cols-1 gap-3 sm:grid-cols-2">
                      {renderStringInput("title", "Title")}
                      {renderStringInput("artist", "Artist")}
                      {renderStringInput("album", "Album")}
                      {renderStringInput("albumArtist", "Album Artist")}
                      {renderStringInput("genre", "Genre")}
                      {renderStringInput("composer", "Composer")}
                      {renderStringInput("copyright", "Copyright")}
                      {renderStringInput("encodedBy", "Encoded By / Software")}
                    </div>
                  </div>

                  {/* Wandel Branding + Custom Audio Tags */}
                  <div className="rounded-xl border border-indigo-500/30 bg-indigo-500/5 p-3.5 space-y-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-semibold text-indigo-400">
                        Wandel Branding &amp; Custom Audio Tags
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          setDraft((prev) => ({
                            ...prev,
                            strings: {
                              ...prev.strings,
                              copyright: { op: "set", value: "© Wandel" },
                              encodedBy: { op: "set", value: "Wandel" },
                              comment: { op: "set", value: "Created with Wandel" },
                            },
                          }))
                        }
                        className="rounded-lg border border-indigo-500/40 bg-indigo-600/20 px-2.5 py-1 text-[10px] font-semibold text-indigo-400 hover:bg-indigo-600/30 cursor-pointer"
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
                          : selectedTracks[0]?.customTags ?? []
                      }
                      onChange={(next) =>
                        setDraft((prev) => ({
                          ...prev,
                          customTags: next.length === 0 ? { op: "clear" } : { op: "set", value: next },
                        }))
                      }
                    />
                  </div>

                  {/* Numeric Frames */}
                  <div className="grid grid-cols-2 gap-3 sm:grid-cols-6">
                    {renderNumInput("year", "Year")}
                    {renderNumInput("trackNumber", "Track #")}
                    {renderNumInput("trackTotal", "of Total")}
                    {renderNumInput("discNumber", "Disc #")}
                    {renderNumInput("discTotal", "of Discs")}
                    {renderNumInput("bpm", "BPM")}
                  </div>

                  {/* Comment & Lyrics */}
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    {renderStringInput("comment", "Comment", true)}
                    {renderStringInput("lyrics", "Lyrics", true)}
                  </div>

                  {/* Bulk Power Tools Strip */}
                  <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-200 bg-zinc-50/80 px-3.5 py-2.5 dark:border-zinc-800 dark:bg-zinc-900/50">
                    <div className="flex flex-wrap items-center gap-4">
                      <label className="flex items-center gap-2 text-xs font-medium text-zinc-700 dark:text-zinc-300 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={autoNumber}
                          onChange={(e) => setAutoNumber(e.target.checked)}
                          className="h-3.5 w-3.5 accent-indigo-600"
                        />
                        <span>Auto-Number Tracks (1..{selectedTracks.length})</span>
                      </label>
                      {autoNumber && (
                        <label className="flex items-center gap-1.5 text-[11px] text-zinc-500">
                          <span>Start at</span>
                          <input
                            type="number"
                            min={1}
                            value={autoStartAt}
                            onChange={(e) =>
                              setAutoStartAt(
                                Math.max(1, Number.parseInt(e.target.value, 10) || 1)
                              )
                            }
                            className="w-14 rounded border border-zinc-300 bg-white px-1.5 py-0.5 text-xs dark:border-zinc-700 dark:bg-zinc-900"
                          />
                        </label>
                      )}
                      <label className="flex items-center gap-1.5 text-xs text-zinc-600 dark:text-zinc-300">
                        <Sparkles className="h-3.5 w-3.5 text-amber-500" />
                        <span>Case:</span>
                        <select
                          value={draft.textTransform}
                          onChange={(e) =>
                            setDraft((d) => ({
                              ...d,
                              textTransform: e.target.value as TagTextTransform,
                            }))
                          }
                          className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[11px] dark:border-zinc-700 dark:bg-zinc-900"
                        >
                          <option value="none">No Change</option>
                          <option value="title_case">Title Case</option>
                          <option value="uppercase">UPPERCASE</option>
                          <option value="lowercase">lowercase</option>
                          <option value="trim">Trim Whitespace</option>
                          <option value="underscores_to_spaces">_ to Spaces</option>
                        </select>
                      </label>
                    </div>
                    <button
                      type="button"
                      disabled={saving}
                      onClick={() => void handleStripAll()}
                      className="flex items-center gap-1 rounded-lg border border-rose-200 px-2.5 py-1 text-[11px] font-medium text-rose-600 hover:bg-rose-50 dark:border-rose-900/50 dark:text-rose-400 dark:hover:bg-rose-950/40 cursor-pointer"
                    >
                      <Trash2 className="h-3 w-3" />
                      Strip All Tags
                    </button>
                  </div>
                </div>
              ) : tab === "from_filename" ? (
                <div className="space-y-4">
                  <div className="space-y-2">
                    <label className="text-xs font-medium text-zinc-700 dark:text-zinc-300">
                      Filename Pattern (supports {"{track}"}, {"{artist}"}, {"{title}"}, {"{album}"}, {"{year}"}, {"{disc}"}, {"{genre}"})
                    </label>
                    <input
                      type="text"
                      value={fnPattern}
                      onChange={(e) => setFnPattern(e.target.value)}
                      className="w-full rounded-xl border border-zinc-200 bg-white px-3 py-2 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-900"
                    />
                    <div className="flex flex-wrap gap-1.5">
                      {FILENAME_PATTERNS.map((pat) => (
                        <button
                          key={pat}
                          type="button"
                          onClick={() => setFnPattern(pat)}
                          className="rounded-lg border border-zinc-200 bg-zinc-50 px-2 py-1 font-mono text-[10px] text-zinc-600 hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
                        >
                          {pat}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="overflow-hidden rounded-xl border border-zinc-200 dark:border-zinc-800">
                    <table className="w-full text-left text-[11px]">
                      <thead className="bg-zinc-50 text-zinc-500 dark:bg-zinc-900">
                        <tr>
                          <th className="px-3 py-2">Filename</th>
                          <th className="px-2 py-2">Track</th>
                          <th className="px-2 py-2">Artist</th>
                          <th className="px-2 py-2">Title</th>
                          <th className="px-2 py-2">Status</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                        {fnPreviews.map((p) => (
                          <tr key={p.path}>
                            <td className="max-w-[200px] truncate px-3 py-1.5 font-mono text-zinc-700 dark:text-zinc-300">
                              {p.fileName}
                            </td>
                            <td className="px-2 py-1.5">{p.trackNumber ?? "-"}</td>
                            <td className="px-2 py-1.5">{p.artist ?? "-"}</td>
                            <td className="px-2 py-1.5 font-medium">{p.title ?? "-"}</td>
                            <td className="px-2 py-1.5">
                              {p.matched ? (
                                <span className="inline-flex items-center gap-0.5 text-emerald-600 dark:text-emerald-400">
                                  <Check className="h-3 w-3" /> Match
                                </span>
                              ) : (
                                <span className="text-zinc-400">No match</span>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              ) : (
                <div className="space-y-4">
                  <div className="space-y-2">
                    <label className="text-xs font-medium text-zinc-700 dark:text-zinc-300">
                      Output Filename Template (supports {"{track:02}"}, {"{track}"}, {"{disc}"}, {"{title}"}, {"{artist}"}, {"{album}"}, {"{year}"})
                    </label>
                    <input
                      type="text"
                      value={renamePattern}
                      onChange={(e) => setRenamePattern(e.target.value)}
                      className="w-full rounded-xl border border-zinc-200 bg-white px-3 py-2 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-900"
                    />
                    <div className="flex flex-wrap gap-1.5">
                      {RENAME_PATTERNS.map((pat) => (
                        <button
                          key={pat}
                          type="button"
                          onClick={() => setRenamePattern(pat)}
                          className="rounded-lg border border-zinc-200 bg-zinc-50 px-2 py-1 font-mono text-[10px] text-zinc-600 hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
                        >
                          {pat}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="overflow-hidden rounded-xl border border-zinc-200 dark:border-zinc-800">
                    <table className="w-full text-left text-[11px]">
                      <thead className="bg-zinc-50 text-zinc-500 dark:bg-zinc-900">
                        <tr>
                          <th className="px-3 py-2">Current Filename</th>
                          <th className="px-3 py-2">New Filename</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                        {renamePreviews.map((p) => (
                          <tr key={p.oldPath}>
                            <td className="px-3 py-1.5 font-mono text-zinc-500">
                              {p.oldName}
                            </td>
                            <td
                              className={`px-3 py-1.5 font-mono ${
                                p.changed
                                  ? "font-semibold text-indigo-600 dark:text-indigo-400"
                                  : "text-zinc-400"
                              }`}
                            >
                              {p.newName}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}
            </div>

            {/* Footer Action Bar */}
            <div className="flex items-center justify-between border-t border-zinc-200 bg-zinc-50/70 px-5 py-3 dark:border-zinc-800 dark:bg-zinc-900/50">
              <div className="text-xs text-zinc-600 dark:text-zinc-400">
                {feedback ??
                  (selectedTracks.length > 1
                    ? `Bulk editing ${selectedTracks.length} tracks (<Multiple Values> fields stay untouched)`
                    : selectedTracks.length === 1
                    ? `Editing ${selectedTracks[0].fileName}`
                    : "No tracks selected")}
              </div>
              <div className="flex items-center gap-2">
                {tab === "tags" && hasDraftChanges && (
                  <button
                    type="button"
                    onClick={() => {
                      setDraft(EMPTY_DRAFT());
                      setAutoNumber(false);
                    }}
                    className="rounded-xl border border-zinc-200 px-3 py-1.5 text-xs font-medium text-zinc-600 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-300 cursor-pointer"
                  >
                    Revert
                  </button>
                )}
                {tab === "tags" ? (
                  <button
                    type="button"
                    disabled={saving || activeSelectionPaths.length === 0 || !hasDraftChanges}
                    onClick={() => void handleSaveTags()}
                    className="flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-700 disabled:opacity-40 cursor-pointer"
                  >
                    {saving ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Save className="h-3.5 w-3.5" />
                    )}
                    Apply to {activeSelectionPaths.length} Track(s)
                  </button>
                ) : tab === "from_filename" ? (
                  <button
                    type="button"
                    disabled={saving || activeSelectionPaths.length === 0}
                    onClick={() => void handleApplyFromFilename()}
                    className="flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-700 disabled:opacity-40 cursor-pointer"
                  >
                    {saving ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Wand2 className="h-3.5 w-3.5" />
                    )}
                    Apply Parsed Tags
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={saving || renamePreviews.filter((p) => p.changed).length === 0}
                    onClick={() => void handleApplyRename()}
                    className="flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-indigo-700 disabled:opacity-40 cursor-pointer"
                  >
                    {saving ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <FileAudio className="h-3.5 w-3.5" />
                    )}
                    Rename {renamePreviews.filter((p) => p.changed).length} File(s)
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
