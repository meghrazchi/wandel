import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Camera,
  Check,
  Download,
  FileImage,
  FolderPlus,
  Loader2,
  MapPinOff,
  RefreshCw,
  Save,
  ShieldAlert,
  Sparkles,
  Star,
  Trash2,
  Upload,
  Wand2,
  X,
} from "lucide-react";
import {
  BatchMetaWriteResult,
  CustomMetadataTag,
  DigitalSourceType,
  FieldPatch,
  ImageMetaInfo,
  ImageMetaPatch,
  ImageRenamePreview,
  formatBytes,
} from "../types";
import { CustomTagsEditor } from "./CustomTagsEditor";

interface ImageMetaEditorModalProps {
  paths: string[];
  initialSelectedPath?: string | null;
  onClose: () => void;
  onStatus?: (msg: string) => void;
  onFilesRenamed?: (pairs: [string, string][]) => void;
}

type ModalTab = "details" | "ai" | "rename";

type EditableStringKey =
  | "title"
  | "description"
  | "creator"
  | "copyright"
  | "credit"
  | "software"
  | "dateCreated"
  | "city"
  | "country"
  | "webStatement"
  | "aiGenerator"
  | "aiModel"
  | "aiPrompt"
  | "aiSeed";

type DraftState = {
  strings: Record<EditableStringKey, FieldPatch<string>>;
  keywords: FieldPatch<string[]>;
  rating: FieldPatch<number>;
  digitalSourceType: FieldPatch<DigitalSourceType>;
  allowAiTraining: FieldPatch<boolean>;
  customTags: FieldPatch<CustomMetadataTag[]>;
  stripExifGps: boolean;
};

const EMPTY_DRAFT = (): DraftState => ({
  strings: {
    title: { op: "keep" },
    description: { op: "keep" },
    creator: { op: "keep" },
    copyright: { op: "keep" },
    credit: { op: "keep" },
    software: { op: "keep" },
    dateCreated: { op: "keep" },
    city: { op: "keep" },
    country: { op: "keep" },
    webStatement: { op: "keep" },
    aiGenerator: { op: "keep" },
    aiModel: { op: "keep" },
    aiPrompt: { op: "keep" },
    aiSeed: { op: "keep" },
  },
  keywords: { op: "keep" },
  rating: { op: "keep" },
  digitalSourceType: { op: "keep" },
  allowAiTraining: { op: "keep" },
  customTags: { op: "keep" },
  stripExifGps: false,
});

const DIGITAL_SOURCE_OPTIONS: { value: DigitalSourceType; label: string; hint: string }[] = [
  { value: "unspecified", label: "Unspecified", hint: "No IPTC DigitalSourceType declared" },
  {
    value: "digital_capture",
    label: "Camera / Real Photo (digitalCapture)",
    hint: "Captured directly with a real camera sensor",
  },
  {
    value: "trained_algorithmic_media",
    label: "AI Generated (trainedAlgorithmicMedia)",
    hint: "Created by a generative AI model (Midjourney, Flux, Imagen, DALL-E)",
  },
  {
    value: "composite_with_trained_algorithmic_media",
    label: "AI Edited / Composite (compositeWithTrainedAlgorithmicMedia)",
    hint: "Photo edited or composited with generative AI tools",
  },
  {
    value: "algorithmic_media",
    label: "Algorithmic / Procedural (algorithmicMedia)",
    hint: "Created purely by non-AI algorithms or shaders",
  },
  {
    value: "digital_art",
    label: "Digital Art / Illustration (digitalArt)",
    hint: "Hand-crafted digital artwork or 3D render",
  },
];

function isAiSource(dst: DigitalSourceType): boolean {
  return (
    dst === "trained_algorithmic_media" ||
    dst === "composite_with_trained_algorithmic_media"
  );
}

function sharedString(
  selected: ImageMetaInfo[],
  key: EditableStringKey
): { mixed: boolean; value: string } {
  if (selected.length === 0) return { mixed: false, value: "" };
  const first = selected[0][key] ?? "";
  for (let i = 1; i < selected.length; i++) {
    if ((selected[i][key] ?? "") !== first) return { mixed: true, value: "" };
  }
  return { mixed: false, value: first };
}

function sharedKeywords(selected: ImageMetaInfo[]): { mixed: boolean; value: string } {
  if (selected.length === 0) return { mixed: false, value: "" };
  const first = selected[0].keywords.join(", ");
  for (let i = 1; i < selected.length; i++) {
    if (selected[i].keywords.join(", ") !== first) return { mixed: true, value: "" };
  }
  return { mixed: false, value: first };
}

function sharedRating(selected: ImageMetaInfo[]): { mixed: boolean; value: number | null } {
  if (selected.length === 0) return { mixed: false, value: null };
  const first = selected[0].rating;
  for (let i = 1; i < selected.length; i++) {
    if (selected[i].rating !== first) return { mixed: true, value: null };
  }
  return { mixed: false, value: first };
}

function sharedSourceType(
  selected: ImageMetaInfo[]
): { mixed: boolean; value: DigitalSourceType } {
  if (selected.length === 0) return { mixed: false, value: "unspecified" };
  const first = selected[0].digitalSourceType;
  for (let i = 1; i < selected.length; i++) {
    if (selected[i].digitalSourceType !== first) return { mixed: true, value: "unspecified" };
  }
  return { mixed: false, value: first };
}

function sharedAllowTraining(
  selected: ImageMetaInfo[]
): { mixed: boolean; value: boolean | null } {
  if (selected.length === 0) return { mixed: false, value: null };
  const first = selected[0].allowAiTraining;
  for (let i = 1; i < selected.length; i++) {
    if (selected[i].allowAiTraining !== first) return { mixed: true, value: null };
  }
  return { mixed: false, value: first };
}

export function ImageMetaEditorModal({
  paths,
  initialSelectedPath = null,
  onClose,
  onStatus,
  onFilesRenamed,
}: ImageMetaEditorModalProps) {
  const [orderedPaths, setOrderedPaths] = useState<string[]>(paths);
  const [images, setImages] = useState<ImageMetaInfo[]>([]);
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
  const [renamePattern, setRenamePattern] = useState("{date}_{title}_{seq:03}");
  const [renamePreviews, setRenamePreviews] = useState<ImageRenamePreview[]>([]);

  const loadMeta = useCallback(async (targetPaths: string[]) => {
    setLoading(true);
    setError(null);
    if (targetPaths.length === 0) {
      setImages([]);
      setDraft(EMPTY_DRAFT());
      setLoading(false);
      return;
    }
    try {
      const list = await invoke<ImageMetaInfo[]>("read_image_meta_batch", {
        paths: targetPaths,
      });
      setImages(list);
      setDraft(EMPTY_DRAFT());
    } catch (err) {
      setError(`Failed to read image metadata: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadMeta(orderedPaths);
  }, [orderedPaths, loadMeta]);

  const handleAddFiles = async () => {
    const picked = await open({
      title: "Add Photos to Metadata & AI Provenance Editor",
      multiple: true,
      filters: [
        {
          name: "Images (JPEG, PNG, WebP)",
          extensions: ["jpg", "jpeg", "png", "webp"],
        },
      ],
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

  const selectedImages = useMemo(
    () => images.filter((img) => selectedPaths.has(img.path)),
    [images, selectedPaths]
  );

  const targetPaths = useMemo(
    () => selectedImages.map((img) => img.path),
    [selectedImages]
  );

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

  const selectAll = () => {
    setDraft(EMPTY_DRAFT());
    setSelectedPaths(new Set(images.map((img) => img.path)));
  };

  const hasDirtyChanges = useMemo(() => {
    const sDirty = Object.values(draft.strings).some((p) => p.op !== "keep");
    return (
      sDirty ||
      draft.keywords.op !== "keep" ||
      draft.rating.op !== "keep" ||
      draft.digitalSourceType.op !== "keep" ||
      draft.allowAiTraining.op !== "keep" ||
      draft.customTags.op !== "keep" ||
      draft.stripExifGps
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

  const setKeywordsField = (raw: string) => {
    const list = raw
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    setDraft((prev) => ({
      ...prev,
      keywords: list.length === 0 ? { op: "clear" } : { op: "set", value: list },
    }));
  };

  const handleSave = async () => {
    if (targetPaths.length === 0) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const patch: ImageMetaPatch = {
        ...draft.strings,
        keywords: draft.keywords,
        rating: draft.rating,
        digitalSourceType: draft.digitalSourceType,
        allowAiTraining: draft.allowAiTraining,
        customTags: draft.customTags,
        stripExifGps: draft.stripExifGps,
      };
      const res = await invoke<BatchMetaWriteResult>("write_image_meta_batch", {
        paths: targetPaths,
        patch,
      });
      const msg =
        res.failed.length === 0
          ? `Losslessly updated metadata on ${res.updated} photo${res.updated === 1 ? "" : "s"}`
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

  const handleStripGpsOnly = async () => {
    if (targetPaths.length === 0) return;
    const ok = window.confirm(
      `Losslessly strip camera EXIF/GPS data from ${targetPaths.length} photo${targetPaths.length === 1 ? "" : "s"} while keeping XMP & AI provenance tags?`
    );
    if (!ok) return;
    setBusy(true);
    setError(null);
    try {
      const res = await invoke<BatchMetaWriteResult>("strip_image_gps_batch", {
        paths: targetPaths,
      });
      const msg = `Stripped EXIF/GPS from ${res.updated} photo${res.updated === 1 ? "" : "s"} (XMP & AI tags kept)`;
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`Strip EXIF/GPS failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleStripAll = async () => {
    if (targetPaths.length === 0) return;
    const ok = window.confirm(
      `Losslessly remove ALL EXIF, GPS, XMP, and AI provenance metadata from ${targetPaths.length} photo${targetPaths.length === 1 ? "" : "s"}? Pixels remain untouched.`
    );
    if (!ok) return;
    setBusy(true);
    setError(null);
    try {
      const res = await invoke<BatchMetaWriteResult>("strip_image_meta_batch", {
        paths: targetPaths,
      });
      const msg = `Stripped all metadata from ${res.updated} photo${res.updated === 1 ? "" : "s"}`;
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`Strip all metadata failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleExportCsv = async () => {
    const exportPaths = targetPaths.length > 0 ? targetPaths : orderedPaths;
    if (exportPaths.length === 0) return;
    const dest = await save({
      title: "Export Image Metadata & AI Tags to CSV",
      defaultPath: "wandel_photo_metadata.csv",
      filters: [{ name: "CSV Spreadsheet", extensions: ["csv"] }],
    });
    if (!dest) return;
    setBusy(true);
    setError(null);
    try {
      const [count, bytes] = await invoke<[number, number]>("export_image_meta_csv", {
        paths: exportPaths,
        outputPath: dest,
      });
      const msg = `Exported ${count} photo metadata row${count === 1 ? "" : "s"} to CSV (${(bytes / 1024).toFixed(1)} KB)`;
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
      title: "Import Edited Image Metadata CSV",
      multiple: false,
      filters: [{ name: "CSV Spreadsheet", extensions: ["csv"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setBusy(true);
    setError(null);
    try {
      const res = await invoke<BatchMetaWriteResult>("import_image_meta_csv", {
        csvPath: picked,
      });
      const msg =
        res.failed.length === 0
          ? `Imported CSV metadata into ${res.updated} photo${res.updated === 1 ? "" : "s"}`
          : `Imported ${res.updated}, failed ${res.failed.length}: ${res.failed[0][1]}`;
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`CSV import failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleAutoDetectAi = async () => {
    if (targetPaths.length === 0) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await invoke<BatchMetaWriteResult>("auto_detect_ai_image_meta_batch", {
        paths: targetPaths,
      });
      const msg =
        res.updated > 0
          ? `Auto-detected PNG AI parameters & wrote IPTC XMP on ${res.updated} photo${res.updated === 1 ? "" : "s"}`
          : "No Stable Diffusion / ComfyUI / Midjourney PNG tEXt parameters found in selected photos";
      setNotice(msg);
      onStatus?.(msg);
      await loadMeta(orderedPaths);
    } catch (err) {
      setError(`AI auto-detect failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handlePreviewRename = async () => {
    if (targetPaths.length === 0) return;
    setBusy(true);
    setError(null);
    try {
      const list = await invoke<ImageRenamePreview[]>("preview_rename_images_from_meta", {
        paths: targetPaths,
        pattern: renamePattern,
      });
      setRenamePreviews(list);
    } catch (err) {
      setError(`Rename preview failed: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleApplyRename = async () => {
    if (targetPaths.length === 0) return;
    setBusy(true);
    setError(null);
    try {
      const pairs = await invoke<[string, string][]>("apply_rename_images_from_meta", {
        paths: targetPaths,
        pattern: renamePattern,
      });
      const map = new Map(pairs);
      setOrderedPaths((prev) => prev.map((p) => map.get(p) ?? p));
      setSelectedPaths((prev) => new Set(Array.from(prev).map((p) => map.get(p) ?? p)));
      onFilesRenamed?.(pairs);
      const msg = `Renamed ${pairs.length} photo${pairs.length === 1 ? "" : "s"} from metadata`;
      setNotice(msg);
      onStatus?.(msg);
      setRenamePreviews([]);
    } catch (err) {
      setError(`Rename failed: ${String(err)}`);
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
    const shared = sharedString(selectedImages, key);
    const patch = draft.strings[key];
    const displayValue =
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
              <span className="ml-1.5 text-[10px] text-indigo-400 font-semibold">
                edited
              </span>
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
            value={displayValue}
            onChange={(e) => setStringField(key, e.target.value)}
            placeholder={ph}
            className="w-full rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
          />
        ) : (
          <input
            type="text"
            value={displayValue}
            onChange={(e) => setStringField(key, e.target.value)}
            placeholder={ph}
            className="w-full rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
          />
        )}
      </div>
    );
  };

  const kwShared = sharedKeywords(selectedImages);
  const kwDisplay =
    draft.keywords.op === "set"
      ? draft.keywords.value.join(", ")
      : draft.keywords.op === "clear"
      ? ""
      : kwShared.mixed
      ? ""
      : kwShared.value;

  const ratingShared = sharedRating(selectedImages);
  const currentRating =
    draft.rating.op === "set"
      ? draft.rating.value
      : draft.rating.op === "clear"
      ? 0
      : ratingShared.mixed
      ? null
      : ratingShared.value ?? 0;

  const dstShared = sharedSourceType(selectedImages);
  const currentDst: DigitalSourceType | "__mixed__" =
    draft.digitalSourceType.op === "set"
      ? draft.digitalSourceType.value
      : draft.digitalSourceType.op === "clear"
      ? "unspecified"
      : dstShared.mixed
      ? "__mixed__"
      : dstShared.value;

  const trainShared = sharedAllowTraining(selectedImages);
  const currentTrain: "unspecified" | "allow" | "disallow" | "__mixed__" =
    draft.allowAiTraining.op === "set"
      ? draft.allowAiTraining.value
        ? "allow"
        : "disallow"
      : draft.allowAiTraining.op === "clear"
      ? "unspecified"
      : trainShared.mixed
      ? "__mixed__"
      : trainShared.value === true
      ? "allow"
      : trainShared.value === false
      ? "disallow"
      : "unspecified";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4">
      <div className="w-full max-w-5xl max-h-[88vh] flex flex-col rounded-2xl border border-zinc-800 bg-zinc-950 text-zinc-100 shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-zinc-800 px-5 py-3.5 bg-zinc-900/60">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-violet-500/15 text-violet-400">
              <Camera className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Photo Metadata & AI Provenance Editor
              </h2>
              <p className="text-[11px] text-zinc-400">
                Lossless XMP / IPTC DigitalSourceType / EXIF editor for JPEG, PNG & WebP (zero pixel re-encoding)
              </p>
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={busy || orderedPaths.length === 0}
              onClick={handleExportCsv}
              className="flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1.5 text-[11px] text-zinc-200 hover:bg-zinc-700 disabled:opacity-40"
              title="Export metadata of selected photos to CSV"
            >
              <Download className="w-3.5 h-3.5" />
              Export CSV
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleImportCsv}
              className="flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1.5 text-[11px] text-zinc-200 hover:bg-zinc-700 disabled:opacity-40"
              title="Bulk-import edited metadata from a CSV file"
            >
              <Upload className="w-3.5 h-3.5" />
              Import CSV
            </button>
            <button
              type="button"
              onClick={() => void loadMeta(orderedPaths)}
              disabled={loading || busy}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
              title="Reload metadata from disk"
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
          {/* Left Pane: Multi-select photo list */}
          <div className="w-72 shrink-0 border-r border-zinc-800 flex flex-col bg-zinc-950/80">
            <div className="flex items-center justify-between px-3 py-2 border-b border-zinc-800/80">
              <span className="text-[11px] font-medium text-zinc-400">
                {selectedImages.length} / {images.length} selected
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
                {images.length > 1 && (
                  <button
                    type="button"
                    onClick={selectAll}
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
                  Reading metadata...
                </div>
              ) : images.length === 0 ? (
                <div className="flex flex-col items-center justify-center gap-2.5 p-6 text-center">
                  <FileImage className="w-8 h-8 text-zinc-600" />
                  <p className="text-xs text-zinc-400">
                    No photos loaded yet. Add JPEG, PNG, or WebP files to inspect or bulk-edit metadata & AI provenance tags.
                  </p>
                  <button
                    type="button"
                    onClick={handleAddFiles}
                    className="rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
                  >
                    Add Photos...
                  </button>
                </div>
              ) : (
                images.map((img) => {
                  const isSel = selectedPaths.has(img.path);
                  const aiTagged = isAiSource(img.digitalSourceType);
                  return (
                    <div
                      key={img.path}
                      onClick={(e) => toggleSelect(img.path, !e.metaKey && !e.ctrlKey)}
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
                            toggleSelect(img.path, false);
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
                            {img.fileName}
                          </div>
                          <div className="flex items-center gap-1.5 text-[10px] text-zinc-500 mt-0.5">
                            <span>{img.format}</span>
                            <span>{img.width}x{img.height}</span>
                            <span>{formatBytes(img.sizeBytes)}</span>
                          </div>
                        </div>
                      </div>
                      <div className="flex flex-wrap items-center gap-1 mt-1.5 pl-6">
                        {aiTagged && (
                          <span className="inline-flex items-center gap-0.5 rounded bg-violet-500/20 border border-violet-500/40 px-1.5 py-0.5 text-[9px] font-semibold text-violet-300">
                            <Sparkles className="w-2.5 h-2.5" />
                            AI
                          </span>
                        )}
                        {img.hasXmp && (
                          <span className="rounded bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[9px] font-medium text-emerald-300">
                            XMP
                          </span>
                        )}
                        {img.hasExif && (
                          <span className="rounded bg-sky-500/15 border border-sky-500/30 px-1.5 py-0.5 text-[9px] font-medium text-sky-300">
                            EXIF
                          </span>
                        )}
                        {img.hasGps && (
                          <span className="rounded bg-amber-500/20 border border-amber-500/40 px-1.5 py-0.5 text-[9px] font-semibold text-amber-300">
                            GPS
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Pane: Tabs + Form */}
          <div className="flex-1 flex flex-col min-w-0 overflow-hidden">
            {/* Tabs */}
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
                  AI & Provenance (IPTC)
                </button>
                <button
                  type="button"
                  onClick={() => setTab("rename")}
                  className={`flex items-center gap-1.5 px-3 py-2 text-xs font-medium border-b-2 transition-colors ${
                    tab === "rename"
                      ? "border-emerald-400 text-emerald-300"
                      : "border-transparent text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  <Wand2 className="w-3.5 h-3.5" />
                  Rename from Meta
                </button>
              </div>
              {selectedImages.length > 1 && (
                <span className="text-[11px] text-zinc-400 pb-2">
                  Bulk mode: only edited fields are written
                </span>
              )}
            </div>

            {/* Alerts */}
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

            {/* Tab Content */}
            <div className="flex-1 overflow-y-auto p-5 space-y-4">
              {selectedImages.length === 0 ? (
                <div className="py-16 text-center text-xs text-zinc-500">
                  Select one or more photos on the left to inspect and edit their metadata.
                </div>
              ) : tab === "details" ? (
                <>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                    {renderStringInput("title", "Title (dc:title)", "e.g. Golden Hour in Vienna")}
                    {renderStringInput("creator", "Creator / Photographer (dc:creator)", "e.g. Jane Doe")}
                    {renderStringInput("copyright", "Copyright (dc:rights)", "e.g. Copyright 2026 Jane Doe")}
                    {renderStringInput("credit", "Credit Line (photoshop:Credit)", "e.g. Studio / Agency")}
                  </div>

                  {renderStringInput(
                    "description",
                    "Description / Caption (dc:description)",
                    "Describe the photo or editorial caption...",
                    true
                  )}

                  {/* Keywords */}
                  <div className="flex flex-col gap-1">
                    <div className="flex items-center justify-between">
                      <label className="text-[11px] font-medium text-zinc-400">
                        Keywords / Tags (comma-separated, dc:subject)
                        {draft.keywords.op !== "keep" && (
                          <span className="ml-1.5 text-[10px] text-indigo-400 font-semibold">
                            edited
                          </span>
                        )}
                      </label>
                      {draft.keywords.op !== "keep" && (
                        <button
                          type="button"
                          onClick={() =>
                            setDraft((prev) => ({ ...prev, keywords: { op: "keep" } }))
                          }
                          className="text-[10px] text-zinc-500 hover:text-zinc-300"
                        >
                          Revert
                        </button>
                      )}
                    </div>
                    <input
                      type="text"
                      value={kwDisplay}
                      onChange={(e) => setKeywordsField(e.target.value)}
                      placeholder={
                        draft.keywords.op === "clear"
                          ? "(Will be cleared)"
                          : kwShared.mixed && draft.keywords.op === "keep"
                          ? "<Multiple Values>"
                          : "e.g. sunset, portrait, architecture, editorial"
                      }
                      className="w-full rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-2.5 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
                    />
                  </div>

                  {/* Rating + Software + Date */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3.5 items-end">
                    <div className="flex flex-col gap-1">
                      <div className="flex items-center justify-between">
                        <label className="text-[11px] font-medium text-zinc-400">
                          Rating (xmp:Rating)
                          {draft.rating.op !== "keep" && (
                            <span className="ml-1.5 text-[10px] text-indigo-400 font-semibold">
                              edited
                            </span>
                          )}
                        </label>
                        {draft.rating.op !== "keep" && (
                          <button
                            type="button"
                            onClick={() =>
                              setDraft((prev) => ({ ...prev, rating: { op: "keep" } }))
                            }
                            className="text-[10px] text-zinc-500 hover:text-zinc-300"
                          >
                            Revert
                          </button>
                        )}
                      </div>
                      <div className="flex items-center gap-1 h-8 px-2 rounded-lg border border-zinc-700/80 bg-zinc-900/90">
                        {[1, 2, 3, 4, 5].map((n) => (
                          <button
                            key={n}
                            type="button"
                            onClick={() =>
                              setDraft((prev) => ({
                                ...prev,
                                rating:
                                  currentRating === n
                                    ? { op: "clear" }
                                    : { op: "set", value: n },
                              }))
                            }
                            className="p-0.5"
                            title={`${n} star${n === 1 ? "" : "s"}`}
                          >
                            <Star
                              className={`w-4 h-4 ${
                                currentRating !== null && n <= currentRating
                                  ? "fill-amber-400 text-amber-400"
                                  : "text-zinc-600 hover:text-zinc-400"
                              }`}
                            />
                          </button>
                        ))}
                        {currentRating === null && (
                          <span className="ml-1 text-[10px] text-zinc-500">Mixed</span>
                        )}
                      </div>
                    </div>
                    {renderStringInput("software", "Software (xmp:CreatorTool)", "e.g. Wandel 6.9")}
                    {renderStringInput("dateCreated", "Date Created (ISO)", "e.g. 2026-12-11")}
                  </div>

                  {/* Location + License URL */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
                    {renderStringInput("city", "City (photoshop:City)", "e.g. Vienna")}
                    {renderStringInput("country", "Country (photoshop:Country)", "e.g. Austria")}
                    {renderStringInput(
                      "webStatement",
                      "License URL (xmpRights:WebStatement)",
                      "https://..."
                    )}
                  </div>

                  {/* Quick Wandel Branding Preset + Custom Key-Value Tags */}
                  <div className="rounded-xl border border-indigo-500/30 bg-indigo-500/5 p-3.5 space-y-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-semibold text-indigo-300">
                        Wandel Attribution &amp; Custom XMP Tags
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          setDraft((prev) => ({
                            ...prev,
                            strings: {
                              ...prev.strings,
                              creator: { op: "set", value: "Wandel" },
                              copyright: { op: "set", value: "© Wandel" },
                              credit: { op: "set", value: "Created with Wandel" },
                              software: { op: "set", value: "Wandel" },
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
                          : selectedImages[0]?.customTags ?? []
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
                  {/* AI Provenance Quick Presets */}
                  <div className="rounded-xl border border-violet-500/30 bg-violet-500/10 p-3.5 space-y-2.5">
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2 text-xs font-semibold text-violet-200">
                        <Sparkles className="w-4 h-4 text-violet-400" />
                        IPTC DigitalSourceType (AI Content Disclosure)
                      </div>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          disabled={busy || targetPaths.length === 0}
                          onClick={handleAutoDetectAi}
                          className="flex items-center gap-1 rounded-md border border-violet-400/50 bg-violet-500/20 px-2 py-0.5 text-[10px] font-semibold text-violet-200 hover:bg-violet-500/30 disabled:opacity-40"
                          title="Auto-parse Stable Diffusion / ComfyUI / Midjourney PNG tEXt parameters into IPTC XMP"
                        >
                          <Wand2 className="w-3 h-3" />
                          Auto-Detect PNG AI Prompt
                        </button>
                        {draft.digitalSourceType.op !== "keep" && (
                          <button
                            type="button"
                            onClick={() =>
                              setDraft((prev) => ({
                                ...prev,
                                digitalSourceType: { op: "keep" },
                              }))
                            }
                            className="text-[10px] text-violet-300 hover:underline"
                          >
                            Revert
                          </button>
                        )}
                      </div>
                    </div>
                    <p className="text-[11px] text-zinc-300">
                      Standardized IPTC XMP tag recognized by Google Images, Instagram, Meta, Adobe, and stock agencies to disclose AI-generated or camera-captured media.
                    </p>
                    <select
                      value={currentDst}
                      onChange={(e) => {
                        const v = e.target.value;
                        if (v === "__mixed__") return;
                        setDraft((prev) => ({
                          ...prev,
                          digitalSourceType: {
                            op: "set",
                            value: v as DigitalSourceType,
                          },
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

                  {/* AI Generator Details */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
                    {renderStringInput(
                      "aiGenerator",
                      "AI Generator Tool",
                      "e.g. Midjourney, Flux, Imagen, DALL-E"
                    )}
                    {renderStringInput(
                      "aiModel",
                      "AI Model / Version",
                      "e.g. v6.1, Flux.1-Dev, Imagen 3"
                    )}
                    {renderStringInput("aiSeed", "Generation Seed", "e.g. 4294967295")}
                  </div>

                  {renderStringInput(
                    "aiPrompt",
                    "AI Generation Prompt (wandel:AiPrompt)",
                    "Store or clear the generation prompt in lossless XMP...",
                    true
                  )}

                  {/* PLUS DataMining AI Training Opt-out */}
                  <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2 text-xs font-medium text-zinc-200">
                        <ShieldAlert className="w-4 h-4 text-amber-400" />
                        AI Training & Data Mining Policy (PLUS DataMining)
                      </div>
                      {draft.allowAiTraining.op !== "keep" && (
                        <button
                          type="button"
                          onClick={() =>
                            setDraft((prev) => ({
                              ...prev,
                              allowAiTraining: { op: "keep" },
                            }))
                          }
                          className="text-[10px] text-zinc-400 hover:text-zinc-200"
                        >
                          Revert
                        </button>
                      )}
                    </div>
                    <select
                      value={currentTrain}
                      onChange={(e) => {
                        const v = e.target.value;
                        if (v === "__mixed__") return;
                        setDraft((prev) => ({
                          ...prev,
                          allowAiTraining:
                            v === "unspecified"
                              ? { op: "clear" }
                              : { op: "set", value: v === "allow" },
                        }));
                      }}
                      className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                    >
                      {currentTrain === "__mixed__" && (
                        <option value="__mixed__">&lt;Multiple Values&gt;</option>
                      )}
                      <option value="unspecified">Unspecified</option>
                      <option value="disallow">
                        Prohibit AI Training / Data Mining (DMI-PROHIBITED)
                      </option>
                      <option value="allow">Allow AI Training / Data Mining (DMI-ALLOWED)</option>
                    </select>
                  </div>

                  {/* Privacy option on Save */}
                  <label className="flex items-center gap-2.5 rounded-xl border border-zinc-800 bg-zinc-900/40 px-3.5 py-2.5 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={draft.stripExifGps}
                      onChange={(e) =>
                        setDraft((prev) => ({ ...prev, stripExifGps: e.target.checked }))
                      }
                      className="rounded border-zinc-600 bg-zinc-800 text-indigo-500 focus:ring-indigo-500"
                    />
                    <span className="text-xs text-zinc-300">
                      Also strip camera EXIF & GPS coordinates when saving (keeps XMP & AI provenance tags)
                    </span>
                  </label>
                </>
              ) : tab === "rename" ? (
                <div className="space-y-3.5">
                  <p className="text-xs text-zinc-400">
                    Batch-rename selected photos using embedded metadata tokens:{" "}
                    <code className="text-emerald-300">{"{date}"}</code>,{" "}
                    <code className="text-emerald-300">{"{creator}"}</code>,{" "}
                    <code className="text-emerald-300">{"{title}"}</code>,{" "}
                    <code className="text-emerald-300">{"{city}"}</code>,{" "}
                    <code className="text-emerald-300">{"{country}"}</code>,{" "}
                    <code className="text-emerald-300">{"{source}"}</code>,{" "}
                    <code className="text-emerald-300">{"{seq:03}"}</code>.
                  </p>
                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      value={renamePattern}
                      onChange={(e) => setRenamePattern(e.target.value)}
                      className="flex-1 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-1.5 font-mono text-xs text-zinc-100 focus:border-emerald-500 focus:outline-none"
                    />
                    <button
                      type="button"
                      disabled={busy || targetPaths.length === 0}
                      onClick={handlePreviewRename}
                      className="rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-40"
                    >
                      Preview
                    </button>
                    <button
                      type="button"
                      disabled={busy || targetPaths.length === 0}
                      onClick={handleApplyRename}
                      className="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-40"
                    >
                      Apply Rename
                    </button>
                  </div>
                  {renamePreviews.length > 0 && (
                    <div className="rounded-xl border border-zinc-800 bg-zinc-900/60 divide-y divide-zinc-800/80 max-h-60 overflow-y-auto">
                      {renamePreviews.map((p) => (
                        <div key={p.path} className="flex items-center justify-between px-3 py-2 text-xs">
                          <span className="truncate text-zinc-400">{p.oldName}</span>
                          <span className="mx-2 text-zinc-600">-&gt;</span>
                          <span className={`truncate font-medium ${p.changed ? "text-emerald-300" : "text-zinc-500"}`}>
                            {p.newName}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              ) : null}
            </div>

            {/* Footer Actions */}
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800 px-5 py-3 bg-zinc-900/60">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={busy || targetPaths.length === 0}
                  onClick={handleStripGpsOnly}
                  className="flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-300 hover:bg-amber-500/20 disabled:opacity-40"
                >
                  <MapPinOff className="w-3.5 h-3.5" />
                  Strip EXIF/GPS Only
                </button>
                <button
                  type="button"
                  disabled={busy || targetPaths.length === 0}
                  onClick={handleStripAll}
                  className="flex items-center gap-1.5 rounded-lg border border-red-500/40 bg-red-500/10 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-500/20 disabled:opacity-40"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  Strip All Metadata
                </button>
              </div>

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
                  Save to {targetPaths.length} Photo{targetPaths.length === 1 ? "" : "s"}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
