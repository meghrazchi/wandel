import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  Camera,
  Clapperboard,
  Command,
  Cpu,
  HelpCircle,
  History,
  Mic,
  Moon,
  Plug,
  QrCode,
  Radio,
  Sun,
  Tag,
  UploadCloud,
  X,
  Zap,
} from "lucide-react";
import { CommandPalette, PaletteAction } from "./components/CommandPalette";
import { DropZone } from "./components/DropZone";
import { FileQueue } from "./components/FileQueue";
import { SettingsPanel } from "./components/SettingsPanel";
import { WandelButton } from "./components/WandelButton";
import { WandelIcon } from "./components/WandelIcon";

const AudioPreviewModal = lazy(() =>
  import("./components/AudioPreviewModal").then((m) => ({ default: m.AudioPreviewModal }))
);
const AudioTagEditorModal = lazy(() =>
  import("./components/AudioTagEditorModal").then((m) => ({ default: m.AudioTagEditorModal }))
);
const ImageMetaEditorModal = lazy(() =>
  import("./components/ImageMetaEditorModal").then((m) => ({ default: m.ImageMetaEditorModal }))
);
const VideoMetaEditorModal = lazy(() =>
  import("./components/VideoMetaEditorModal").then((m) => ({ default: m.VideoMetaEditorModal }))
);
const VideoEditorModal = lazy(() =>
  import("./components/VideoEditorModal").then((m) => ({ default: m.VideoEditorModal }))
);
const TtsStudioModal = lazy(() =>
  import("./components/TtsStudioModal").then((m) => ({ default: m.TtsStudioModal }))
);
const DataUrlModal = lazy(() =>
  import("./components/DataUrlModal").then((m) => ({ default: m.DataUrlModal }))
);
const HistoryDrawer = lazy(() =>
  import("./components/HistoryDrawer").then((m) => ({ default: m.HistoryDrawer }))
);
const McpModal = lazy(() =>
  import("./components/McpModal").then((m) => ({ default: m.McpModal }))
);
const MetadataModal = lazy(() =>
  import("./components/MetadataModal").then((m) => ({ default: m.MetadataModal }))
);
const PaletteModal = lazy(() =>
  import("./components/PaletteModal").then((m) => ({ default: m.PaletteModal }))
);
const PdfOrganizerModal = lazy(() =>
  import("./components/PdfOrganizerModal").then((m) => ({ default: m.PdfOrganizerModal }))
);
const PipelineModal = lazy(() =>
  import("./components/PipelineModal").then((m) => ({ default: m.PipelineModal }))
);
const PreviewModal = lazy(() =>
  import("./components/PreviewModal").then((m) => ({ default: m.PreviewModal }))
);
const QrModal = lazy(() =>
  import("./components/QrModal").then((m) => ({ default: m.QrModal }))
);
const ShortcutsModal = lazy(() =>
  import("./components/ShortcutsModal").then((m) => ({ default: m.ShortcutsModal }))
);
const VideoPreviewModal = lazy(() =>
  import("./components/VideoPreviewModal").then((m) => ({ default: m.VideoPreviewModal }))
);
const SubtitleEditorModal = lazy(() =>
  import("./components/SubtitleEditorModal").then((m) => ({ default: m.SubtitleEditorModal }))
);
const WatchFolderModal = lazy(() =>
  import("./components/WatchFolderModal").then((m) => ({ default: m.WatchFolderModal }))
);
import { t } from "./i18n";
import {
  ConversionSettings,
  CustomPreset,
  DEFAULT_SETTINGS,
  DuplicateGroup,
  FileMetadata,
  HardwareCapabilities,
  HistoryEntry,
  ImageFormat,
  LifetimeStats,
  Locale,
  PdfBookmark,
  PdfDiffResult,
  PdfLinkHit,
  PdfPageFit,
  PdfQrHit,
  Preset,
  ProgressEvent,
  QueueItem,
  ResponsiveSetResult,
  SpriteSheetResult,
  VideoTarget,
  WatchConvertedPayload,
  WatchFolderInfo,
} from "./types";

const CUSTOM_PRESETS_KEY = "wandel-custom-presets";
const HISTORY_KEY = "wandel-history";
const STATS_KEY = "wandel-lifetime-stats";
const SETTINGS_KEY = "wandel-settings-v1";

export default function App() {
  const [items, setItems] = useState<QueueItem[]>([]);
  const [settings, setSettings] = useState<ConversionSettings>(() => {
    try {
      const raw = localStorage.getItem(SETTINGS_KEY);
      if (!raw) return DEFAULT_SETTINGS;
      const saved = JSON.parse(raw) as Partial<ConversionSettings>;
      return {
        ...DEFAULT_SETTINGS,
        ...saved,
        image: { ...DEFAULT_SETTINGS.image, ...(saved.image ?? {}) },
        video: { ...DEFAULT_SETTINGS.video, ...(saved.video ?? {}) },
        pdf: { ...DEFAULT_SETTINGS.pdf, ...(saved.pdf ?? {}) },
        output: { ...DEFAULT_SETTINGS.output, ...(saved.output ?? {}) },
      };
    } catch {
      return DEFAULT_SETTINGS;
    }
  });
  const [activePreset, setActivePreset] = useState<string | null>(null);
  const [customPresets, setCustomPresets] = useState<CustomPreset[]>(() => {
    try {
      const raw = localStorage.getItem(CUSTOM_PRESETS_KEY);
      return raw ? (JSON.parse(raw) as CustomPreset[]) : [];
    } catch {
      return [];
    }
  });
  const [history, setHistory] = useState<HistoryEntry[]>(() => {
    try {
      const raw = localStorage.getItem(HISTORY_KEY);
      return raw ? (JSON.parse(raw) as HistoryEntry[]) : [];
    } catch {
      return [];
    }
  });
  const [lifetimeStats, setLifetimeStats] = useState<LifetimeStats>(() => {
    try {
      const raw = localStorage.getItem(STATS_KEY);
      return raw
        ? (JSON.parse(raw) as LifetimeStats)
        : { totalFiles: 0, totalInputBytes: 0, totalOutputBytes: 0 };
    } catch {
      return { totalFiles: 0, totalInputBytes: 0, totalOutputBytes: 0 };
    }
  });
  const [showHistory, setShowHistory] = useState(false);
  const [showWatchModal, setShowWatchModal] = useState(false);
  const [showCommandPalette, setShowCommandPalette] = useState(false);
  const [showQrModal, setShowQrModal] = useState(false);
  const [showMcpModal, setShowMcpModal] = useState(false);
  const [showPipelineModal, setShowPipelineModal] = useState(false);
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [inspectItem, setInspectItem] = useState<QueueItem | null>(null);
  const [audioTagModal, setAudioTagModal] = useState<{
    paths: string[];
    initialSelectedPath: string | null;
  } | null>(null);
  const [imageMetaModal, setImageMetaModal] = useState<{
    paths: string[];
    initialSelectedPath: string | null;
  } | null>(null);
  const [videoMetaModal, setVideoMetaModal] = useState<{
    paths: string[];
    initialSelectedPath: string | null;
  } | null>(null);
  const [videoEditorPaths, setVideoEditorPaths] = useState<string[] | null>(null);
  const [ttsModalState, setTtsModalState] = useState<{ initialPdfPath?: string } | null>(null);
  const [paletteItem, setPaletteItem] = useState<QueueItem | null>(null);
  const [pdfOrganizerItem, setPdfOrganizerItem] = useState<QueueItem | null>(null);
  const [dataUrlItem, setDataUrlItem] = useState<QueueItem | null>(null);
  const [watchFolders, setWatchFolders] = useState<WatchFolderInfo[]>([]);
  const [previewItem, setPreviewItem] = useState<QueueItem | null>(null);
  const [subtitleEditorOpen, setSubtitleEditorOpen] = useState<"edit" | "auto" | "manual" | null>(null);
  const [previewInitialCrop, setPreviewInitialCrop] = useState(false);
  const [hardware, setHardware] = useState<HardwareCapabilities | null>(null);
  const [locale, setLocale] = useState<Locale>(() => {
    return localStorage.getItem("wandel-locale") === "de" ? "de" : "en";
  });
  const [minimizeToTray, setMinimizeToTray] = useState(() => {
    return localStorage.getItem("wandel-minimize-tray") === "true";
  });
  const [isDragging, setIsDragging] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [isConverting, setIsConverting] = useState(false);
  const [mobileTab, setMobileTab] = useState<"queue" | "settings">("queue");
  const [batchSummary, setBatchSummary] = useState<string | null>(null);
  const [darkMode, setDarkMode] = useState(() => {
    const saved = localStorage.getItem("wandel-theme");
    return saved ? saved === "dark" : true;
  });

  // Sync theme class on <html>
  useEffect(() => {
    const root = document.documentElement;
    if (darkMode) root.classList.add("dark");
    else root.classList.remove("dark");
    localStorage.setItem("wandel-theme", darkMode ? "dark" : "light");
  }, [darkMode]);

  const recordHistory = useCallback(
    (entry: Omit<HistoryEntry, "id" | "timestamp">) => {
      const full: HistoryEntry = {
        ...entry,
        id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        timestamp: Date.now(),
      };
      setHistory((prev) => {
        const next = [full, ...prev].slice(0, 200);
        localStorage.setItem(HISTORY_KEY, JSON.stringify(next));
        return next;
      });
      setLifetimeStats((prev) => {
        const next: LifetimeStats = {
          totalFiles: prev.totalFiles + 1,
          totalInputBytes: prev.totalInputBytes + entry.inputBytes,
          totalOutputBytes: prev.totalOutputBytes + entry.outputBytes,
        };
        localStorage.setItem(STATS_KEY, JSON.stringify(next));
        return next;
      });
    },
    []
  );

  // Persist active settings across restarts
  useEffect(() => {
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
    } catch {
      // ignore quota errors
    }
  }, [settings]);

  // Sync minimize-to-tray preference with Tauri backend
  useEffect(() => {
    localStorage.setItem("wandel-minimize-tray", String(minimizeToTray));
    invoke("set_minimize_to_tray", { enabled: minimizeToTray }).catch(
      console.error
    );
  }, [minimizeToTray]);

  // Fetch CPU/GPU hardware info & active watch folders on startup
  useEffect(() => {
    invoke<HardwareCapabilities>("get_hardware_info")
      .then(setHardware)
      .catch(console.error);
    invoke<WatchFolderInfo[]>("list_watch_folders")
      .then(setWatchFolders)
      .catch(console.error);

    let unlisten: (() => void) | undefined;
    listen<WatchConvertedPayload>("wandel://watch-converted", (event) => {
      const p = event.payload;
      setWatchFolders((prev) =>
        prev.map((w) =>
          w.folderPath === p.folderPath
            ? { ...w, convertedCount: w.convertedCount + 1 }
            : w
        )
      );
      recordHistory({
        fileName: p.fileName,
        outputPath: p.outputPath,
        inputBytes: p.inputBytes,
        outputBytes: p.outputBytes,
        source: "watch",
      });
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(console.error);

    return () => {
      if (unlisten) unlisten();
    };
  }, [recordHistory]);

  const addPaths = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return;
    setIsInspecting(true);
    setBatchSummary(null);
    try {
      const inspected = await invoke<FileMetadata[]>("inspect_paths", {
        paths,
      });
      setItems((prev) => {
        const existing = new Set(prev.map((i) => i.id));
        const additions: QueueItem[] = inspected
          .filter((meta) => !existing.has(meta.id))
          .map((meta) => ({
            ...meta,
            status: "pending",
            progress: 0,
          }));
        return [...prev, ...additions];
      });
    } catch (err) {
      console.error("Failed to inspect paths:", err);
    } finally {
      setIsInspecting(false);
    }
  }, []);

  // Native Tauri v2 drag-and-drop listener
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const win = getCurrentWindow();
    win
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setIsDragging(true);
        } else if (event.payload.type === "leave") {
          setIsDragging(false);
        } else if (event.payload.type === "drop") {
          setIsDragging(false);
          if (!isConverting) {
            void addPaths(event.payload.paths);
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(console.error);

    return () => {
      if (unlisten) unlisten();
    };
  }, [addPaths, isConverting]);

  const handleAddFiles = useCallback(async () => {
    const selected = await open({
      multiple: true,
      directory: false,
      title: "Select images or videos",
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    await addPaths(paths);
  }, [addPaths]);

  const handleAddFolder = useCallback(async () => {
    const selected = await open({
      multiple: true,
      directory: true,
      title: "Select folder to convert",
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    await addPaths(paths);
  }, [addPaths]);

  const handlePickOutputDir = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: true,
      title: "Select output folder",
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        output: { ...prev.output, outputDir: selected },
      }));
    }
  }, []);

  const handlePickWatermark = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select watermark logo (PNG, SVG, WebP)",
      filters: [{ name: "Images", extensions: ["png", "svg", "webp", "jpg"] }],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        image: {
          ...prev.image,
          watermark: {
            imagePath: selected,
            opacity: prev.image.watermark?.opacity ?? 0.75,
            scalePercent: prev.image.watermark?.scalePercent ?? 18,
            marginPx: prev.image.watermark?.marginPx ?? 24,
            position: prev.image.watermark?.position ?? "bottom_right",
          },
        },
      }));
      setActivePreset(null);
    }
  }, []);

  const handleAddWatchFolder = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: true,
      title: "Select folder to watch for Auto-Wandel",
    });
    if (typeof selected === "string") {
      try {
        const info = await invoke<WatchFolderInfo>("start_watch_folder", {
          folderPath: selected,
          settings,
        });
        setWatchFolders((prev) => [
          ...prev.filter((w) => w.folderPath !== info.folderPath),
          info,
        ]);
      } catch (err) {
        console.error("Failed to start watch folder:", err);
      }
    }
  }, [settings]);

  const handleStopWatchFolder = useCallback(async (folderPath: string) => {
    try {
      await invoke("stop_watch_folder", { folderPath });
      setWatchFolders((prev) => prev.filter((w) => w.folderPath !== folderPath));
    } catch (err) {
      console.error("Failed to stop watch folder:", err);
    }
  }, []);

  const handlePickVideoWatermark = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select video watermark logo (PNG / WebP)",
      filters: [{ name: "Images", extensions: ["png", "webp", "jpg"] }],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        video: {
          ...prev.video,
          watermark: {
            imagePath: selected,
            opacity: 0.8,
            scalePercent: 15,
            marginPx: 24,
            position: "bottom_right",
          },
        },
      }));
    }
  }, []);

  const handleGenerateSocialKit = useCallback(async (item: QueueItem) => {
    const dir = await open({
      multiple: false,
      directory: true,
      title: "Select folder for Social Media Kit (5 platform sizes)",
    });
    if (typeof dir !== "string") return;

    setBatchSummary("Generating 5-platform Social Media Kit...");
    try {
      const files = await invoke<string[]>("generate_social_kit", {
        path: item.path,
        outputDir: dir,
        format: settings.image.format,
      });
      setBatchSummary(`Generated ${files.length} social media assets!`);
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setBatchSummary(`Social kit failed: ${String(err)}`);
    }
  }, [settings.image.format]);

  const handleCreateAnimatedGif = useCallback(async () => {
    const imagePaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imagePaths.length < 2) return;

    const dest = await save({
      title: "Save Animated GIF",
      defaultPath: "wandel_animation.gif",
      filters: [{ name: "GIF Animation", extensions: ["gif"] }],
    });
    if (!dest) return;

    setBatchSummary(`Creating animated GIF from ${imagePaths.length} images...`);
    try {
      const bytes = await invoke<number>("create_animated_gif", {
        paths: imagePaths,
        outputPath: dest,
        delayMs: 300,
        maxWidth: 800,
      });
      setBatchSummary(`Created animated GIF (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Animated GIF failed: ${String(err)}`);
    }
  }, [items]);

  const handleExtractGifFrames = useCallback(async (item: QueueItem) => {
    const dir = await open({
      multiple: false,
      directory: true,
      title: "Select folder for extracted GIF frames",
    });
    if (typeof dir !== "string") return;

    setBatchSummary("Extracting GIF frames in parallel...");
    try {
      const files = await invoke<string[]>("extract_gif_frames", {
        path: item.path,
        outputDir: dir,
        format: "png",
      });
      setBatchSummary(`Extracted ${files.length} GIF frame(s)!`);
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setBatchSummary(`GIF frame extraction failed: ${String(err)}`);
    }
  }, []);

  const handleStitchImages = useCallback(
    async (vertical: boolean) => {
      const imagePaths = items
        .filter((i) => i.mediaKind === "image")
        .map((i) => i.path);
      if (imagePaths.length < 2) return;

      const dest = await save({
        title: `Save ${vertical ? "Vertical" : "Horizontal"} Stitched Image`,
        defaultPath: `wandel_stitch_${vertical ? "v" : "h"}.png`,
        filters: [{ name: "Images", extensions: ["png", "jpg", "webp"] }],
      });
      if (!dest) return;

      const ext = dest.split(".").pop()?.toLowerCase();
      const fmt: ImageFormat =
        ext === "jpg" || ext === "jpeg"
          ? "jpg"
          : ext === "webp"
          ? "webp"
          : "png";

      setBatchSummary(`Stitching ${imagePaths.length} images...`);
      try {
        const bytes = await invoke<number>("stitch_images", {
          paths: imagePaths,
          outputPath: dest,
          vertical,
          gapPx: 0,
          bgHex: "#ffffff",
          settings: { ...settings.image, format: fmt },
        });
        setBatchSummary(`Stitched ${imagePaths.length} images (${(bytes / 1024).toFixed(0)} KB)`);
        await revealItemInDir(dest);
      } catch (err) {
        setBatchSummary(`Image stitch failed: ${String(err)}`);
      }
    },
    [items, settings.image]
  );

  const handleDeblankPdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save PDF Without Blank Pages",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_deblank.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Scanning and removing blank PDF pages...");
    try {
      const [kept, removed, bytes] = await invoke<[number, number, number]>(
        "remove_blank_pdf_pages",
        {
          path: item.path,
          outputPath: dest,
          whiteThreshold: 0.995,
        }
      );
      setBatchSummary(
        `Removed ${removed} blank page(s), kept ${kept} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Remove blank pages failed: ${String(err)}`);
    }
  }, []);

  const handleEditPdfMeta = useCallback(async (item: QueueItem) => {
    const title = window.prompt("PDF Title (leave blank to skip):", "");
    if (title === null) return;
    const author = window.prompt("PDF Author (leave blank to skip):", "");
    if (author === null) return;

    const dest = await save({
      title: "Save PDF with Updated Metadata",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_meta.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Updating PDF metadata...");
    try {
      const bytes = await invoke<number>("set_pdf_metadata", {
        path: item.path,
        outputPath: dest,
        title: title.trim() || null,
        author: author.trim() || null,
        subject: null,
        keywords: null,
      });
      setBatchSummary(`Updated PDF metadata (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF metadata edit failed: ${String(err)}`);
    }
  }, []);

  const handleExportPdfMarkdown = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Export PDF as Markdown",
      defaultPath: item.fileName.replace(/\.pdf$/i, ".md"),
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (!dest) return;

    setBatchSummary("Exporting PDF to Markdown...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("export_pdf_markdown_file", {
        path: item.path,
        outputPath: dest,
      });
      setBatchSummary(
        `Exported ${pages} page(s) to Markdown (${(bytes / 1024).toFixed(1)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF Markdown export failed: ${String(err)}`);
    }
  }, []);

  const handleTwoUpPdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save 2-Up Side-by-Side PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_2up.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Creating 2-Up side-by-side PDF...");
    try {
      const [sheets, bytes] = await invoke<[number, number]>("convert_pdf_two_up", {
        path: item.path,
        outputPath: dest,
        dpi: 150,
      });
      setBatchSummary(
        `Saved 2-Up PDF (${sheets} sheet${sheets === 1 ? "" : "s"}, ${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`2-Up PDF failed: ${String(err)}`);
    }
  }, []);

  const handleBookletPdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Saddle-Stitch Booklet PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_booklet.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Imposing saddle-stitch booklet PDF...");
    try {
      const [sheets, bytes] = await invoke<[number, number]>("create_booklet_pdf", {
        path: item.path,
        outputPath: dest,
        dpi: 150,
      });
      setBatchSummary(
        `Saved Booklet PDF (${sheets} 2-up sheet${sheets === 1 ? "" : "s"}, ${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Booklet PDF failed: ${String(err)}`);
    }
  }, []);

  const handleNormalizePdf = useCallback(async (item: QueueItem) => {
    const useLetter = window.confirm(
      "Normalize all pages to US Letter? Click OK for US Letter, or Cancel for ISO A4."
    );
    const pageFit = useLetter ? "letter" : "a4";
    const dest = await save({
      title: `Save Normalized ${useLetter ? "US Letter" : "A4"} PDF`,
      defaultPath: item.fileName.replace(/\.pdf$/i, `_${pageFit}.pdf`),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary(`Normalizing PDF pages to ${useLetter ? "US Letter" : "A4"}...`);
    try {
      const [pages, bytes] = await invoke<[number, number]>("normalize_pdf_pages", {
        path: item.path,
        outputPath: dest,
        pageFit,
        dpi: 150,
      });
      setBatchSummary(
        `Normalized ${pages} page${pages === 1 ? "" : "s"} to ${useLetter ? "Letter" : "A4"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF normalize failed: ${String(err)}`);
    }
  }, []);

  const handlePosterTilePdf = useCallback(async (item: QueueItem) => {
    const gridStr = window.prompt(
      "Poster tile grid (cols x rows, e.g. 2x2 or 3x3):",
      "2x2"
    );
    if (!gridStr) return;
    const parts = gridStr.toLowerCase().split("x");
    const cols = Math.min(6, Math.max(1, Number(parts[0]) || 2));
    const rows = Math.min(6, Math.max(1, Number(parts[1]) || cols));

    const dest = await save({
      title: `Save ${cols}x${rows} Poster Tiled PDF`,
      defaultPath: item.fileName.replace(/\.pdf$/i, `_poster_${cols}x${rows}.pdf`),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary(`Tiling PDF into ${cols}x${rows} printable poster pages...`);
    try {
      const [tiles, bytes] = await invoke<[number, number]>("tile_pdf_poster", {
        path: item.path,
        outputPath: dest,
        cols,
        rows,
        dpi: 150,
      });
      setBatchSummary(
        `Saved ${cols}x${rows} Poster PDF (${tiles} page${tiles === 1 ? "" : "s"}, ${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF poster tile failed: ${String(err)}`);
    }
  }, []);

  const handleHeaderFooterPdf = useCallback(async (item: QueueItem) => {
    const header = window.prompt(
      "Top header text (optional; supports {n} and {total}):",
      ""
    );
    if (header === null) return;
    const footer = window.prompt(
      "Bottom footer text (optional; supports {n} and {total}):",
      "Page {n} of {total}"
    );
    if (footer === null) return;
    if (!header.trim() && !footer.trim()) return;

    const dest = await save({
      title: "Save PDF with Header & Footer",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_hf.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Stamping vector header & footer onto PDF...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("stamp_pdf_header_footer", {
        path: item.path,
        outputPath: dest,
        header: header.trim() || null,
        footer: footer.trim() || null,
      });
      setBatchSummary(
        `Stamped header/footer on ${pages} page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF header/footer failed: ${String(err)}`);
    }
  }, []);

  const handleGrayscalePdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Grayscale Print-Saver PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_gray.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Converting PDF to 8-bit DeviceGray print-saver...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("convert_pdf_grayscale", {
        path: item.path,
        outputPath: dest,
        dpi: 150,
        quality: 80,
      });
      setBatchSummary(
        `Saved Grayscale PDF (${pages} page${pages === 1 ? "" : "s"}, ${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Grayscale PDF failed: ${String(err)}`);
    }
  }, []);

  const handleBatesPdf = useCallback(async (item: QueueItem) => {
    const prefix = window.prompt(
      "Bates number prefix (e.g. DOC- or EXHIBIT-):",
      "DOC-"
    );
    if (prefix === null) return;
    const startStr = window.prompt("Starting sequence number:", "1");
    if (startStr === null) return;
    const startNum = Math.max(0, Number.parseInt(startStr, 10) || 1);

    const dest = await save({
      title: "Save Bates-Numbered PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_bates.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Stamping lossless vector Bates numbers...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("bates_number_pdf", {
        path: item.path,
        outputPath: dest,
        prefix,
        startNum,
        digits: 6,
      });
      setBatchSummary(
        `Bates-numbered ${pages} page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Bates numbering failed: ${String(err)}`);
    }
  }, []);

  const handleStampPdfLogo = useCallback(async (item: QueueItem) => {
    const selected = await open({
      title: "Select Logo or Signature Image",
      multiple: false,
      filters: [
        {
          name: "Images",
          extensions: ["png", "svg", "webp", "jpg", "jpeg"],
        },
      ],
    });
    if (!selected || Array.isArray(selected)) return;

    const posInput = window.prompt(
      "Placement (bottom_right, bottom_left, top_right, top_left, center):",
      "bottom_right"
    );
    if (posInput === null) return;
    const posNorm = posInput.trim().toLowerCase().replace(/-/g, "_");
    const position =
      posNorm === "top_left" ||
      posNorm === "top_right" ||
      posNorm === "center" ||
      posNorm === "bottom_left" ||
      posNorm === "bottom_right"
        ? posNorm
        : "bottom_right";

    const scaleStr = window.prompt("Logo width (% of page width, 2 to 95):", "18");
    if (scaleStr === null) return;
    const scalePercent = Math.min(95, Math.max(2, Number.parseFloat(scaleStr) || 18));

    const dest = await save({
      title: "Save Stamped PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_stamped.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Losslessly stamping logo onto PDF...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("stamp_pdf_image", {
        path: item.path,
        logoPath: selected,
        outputPath: dest,
        scalePercent,
        position,
      });
      setBatchSummary(
        `Stamped logo onto ${pages} page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF logo stamp failed: ${String(err)}`);
    }
  }, []);

  const handleAddPdfMargins = useCallback(async (item: QueueItem) => {
    const raw = window.prompt(
      "Margins in PDF points (72 pt = 1 inch). Enter 'left,right,top,bottom' or a single value for all sides (e.g. '36,0,0,0' for a 0.5 in left binding gutter):",
      "36,0,0,0"
    );
    if (raw === null) return;
    const nums = raw
      .split(",")
      .map((s) => Math.max(0, Number.parseFloat(s.trim()) || 0));
    const [leftPt, rightPt, topPt, bottomPt] =
      nums.length === 1
        ? [nums[0], nums[0], nums[0], nums[0]]
        : [nums[0] ?? 0, nums[1] ?? 0, nums[2] ?? 0, nums[3] ?? 0];

    const dest = await save({
      title: "Save PDF with Margins",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_margins.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Losslessly expanding PDF page margins...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("add_pdf_margins", {
        path: item.path,
        outputPath: dest,
        leftPt,
        rightPt,
        topPt,
        bottomPt,
      });
      setBatchSummary(
        `Added margins to ${pages} page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF margin expansion failed: ${String(err)}`);
    }
  }, []);

  const handleStampPdfQr = useCallback(async (item: QueueItem) => {
    const content = window.prompt(
      "URL or text to encode into the QR code:",
      "https://"
    );
    if (!content || !content.trim()) return;

    const posInput = window.prompt(
      "Placement (bottom_right, bottom_left, top_right, top_left, center):",
      "bottom_right"
    );
    if (posInput === null) return;
    const posNorm = posInput.trim().toLowerCase().replace(/-/g, "_");
    const position =
      posNorm === "top_left" ||
      posNorm === "top_right" ||
      posNorm === "center" ||
      posNorm === "bottom_left" ||
      posNorm === "bottom_right"
        ? posNorm
        : "bottom_right";

    const sizeStr = window.prompt("QR code size in PDF points (36 to 220, 72 = 1 inch):", "72");
    if (sizeStr === null) return;
    const sizePt = Math.min(220, Math.max(36, Number.parseFloat(sizeStr) || 72));

    const dest = await save({
      title: "Save QR-Stamped PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_qr.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Losslessly stamping QR code onto PDF...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("stamp_pdf_qr", {
        path: item.path,
        outputPath: dest,
        content: content.trim(),
        sizePt,
        position,
      });
      setBatchSummary(
        `Stamped QR code onto ${pages} page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF QR stamp failed: ${String(err)}`);
    }
  }, []);

  const handleStripPdfAnnots = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Sanitized PDF (No Annotations)",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_clean_annots.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Losslessly stripping PDF comments and annotations...");
    try {
      const [pages, removed, bytes] = await invoke<[number, number, number]>(
        "strip_pdf_annotations",
        {
          path: item.path,
          outputPath: dest,
        }
      );
      setBatchSummary(
        `Stripped ${removed} annotation${removed === 1 ? "" : "s"} across ${pages} page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF annotation stripping failed: ${String(err)}`);
    }
  }, []);

  const handleCropPdfBox = useCallback(async (item: QueueItem) => {
    const raw = window.prompt(
      "Custom PDF region crop (top-left x,y,width,height as 0..1 or percentages, e.g. '10%,10%,80%,80%' or '0.1,0.1,0.8,0.8'):",
      "10%,10%,80%,80%"
    );
    if (raw === null) return;
    const nums = raw.split(",").map((s) => {
      const t = s.trim();
      if (t.endsWith("%")) {
        return (Number.parseFloat(t.slice(0, -1)) || 0) / 100;
      }
      return Number.parseFloat(t) || 0;
    });
    if (nums.length !== 4) {
      setBatchSummary("Expected 4 values: x,y,width,height");
      return;
    }
    const [x, y, width, height] = nums;

    const dest = await save({
      title: "Save Region-Cropped PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_cropped.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Losslessly cropping PDF page region...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("crop_pdf_box", {
        path: item.path,
        outputPath: dest,
        x,
        y,
        width,
        height,
      });
      setBatchSummary(
        `Cropped ${pages} PDF page${pages === 1 ? "" : "s"} (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF region crop failed: ${String(err)}`);
    }
  }, []);

  const handleSplitPdfOddEven = useCallback(async (item: QueueItem) => {
    const outDir = await open({
      title: "Select Output Folder for Odd & Even PDFs",
      directory: true,
      multiple: false,
    });
    if (!outDir || Array.isArray(outDir)) return;

    const stem = item.fileName.replace(/\.pdf$/i, "");
    const sep = outDir.includes("\\") ? "\\" : "/";
    const oddOutputPath = `${outDir}${sep}${stem}_odd.pdf`;
    const evenOutputPath = `${outDir}${sep}${stem}_even.pdf`;

    setBatchSummary("Losslessly splitting PDF into Odd & Even pages...");
    try {
      const [oddPages, evenPages] = await invoke<[number, number, number, number]>(
        "split_pdf_odd_even",
        {
          path: item.path,
          oddOutputPath,
          evenOutputPath,
        }
      );
      setBatchSummary(
        `Split PDF into ${oddPages} odd & ${evenPages} even pages`
      );
      await revealItemInDir(oddOutputPath);
    } catch (err) {
      setBatchSummary(`PDF odd/even split failed: ${String(err)}`);
    }
  }, []);

  const handleDuplicatePdfPages = useCallback(async (item: QueueItem) => {
    const copiesStr = window.prompt("Number of copies per page (2 to 10):", "2");
    if (copiesStr === null) return;
    const copies = Math.min(10, Math.max(2, Number.parseInt(copiesStr, 10) || 2));
    const orderInput = window.prompt(
      "Copy order: 'collated' (1,2, 1,2) or 'uncollated' (1,1, 2,2):",
      "collated"
    );
    if (orderInput === null) return;
    const collate = !orderInput.trim().toLowerCase().startsWith("u");

    const dest = await save({
      title: "Save Duplicated PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, `_${copies}x.pdf`),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary(`Losslessly duplicating PDF pages (${copies}x)...`);
    try {
      const [pages, bytes] = await invoke<[number, number]>("duplicate_pdf_pages", {
        path: item.path,
        outputPath: dest,
        copies,
        collate,
      });
      setBatchSummary(
        `Created ${pages}-page duplicated PDF (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF duplication failed: ${String(err)}`);
    }
  }, []);

  const handleSplitPdfChunks = useCallback(async (item: QueueItem) => {
    const pagesStr = window.prompt("Pages per chunk PDF (e.g. 5):", "5");
    if (pagesStr === null) return;
    const pagesPerChunk = Math.max(1, Number.parseInt(pagesStr, 10) || 5);
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Output Folder for PDF Chunks",
    });
    if (!dir || typeof dir !== "string") return;

    setBatchSummary(`Losslessly splitting PDF into ${pagesPerChunk}-page chunks...`);
    try {
      const files = await invoke<string[]>("split_pdf_chunks", {
        path: item.path,
        outputDir: dir,
        pagesPerChunk,
      });
      setBatchSummary(
        `Split PDF into ${files.length} chunk(s) (${pagesPerChunk} pages/chunk)`
      );
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setBatchSummary(`PDF chunk split failed: ${String(err)}`);
    }
  }, []);

  const handleFourUpPdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save 4-Up Handout PDF (2x2 Grid)",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_4up.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Imposing 4-Up (2x2) PDF handout sheets...");
    try {
      const [sheets, bytes] = await invoke<[number, number]>("convert_pdf_four_up", {
        path: item.path,
        outputPath: dest,
        dpi: settings.pdf.dpi,
      });
      setBatchSummary(
        `Created ${sheets}-sheet 4-Up PDF (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`4-Up PDF failed: ${String(err)}`);
    }
  }, [settings.pdf.dpi]);

  const handleInsertBlankPdfPages = useCallback(async (item: QueueItem) => {
    const stepStr = window.prompt(
      "Insert a blank note page after every N pages (1 = after every page):",
      "1"
    );
    if (stepStr === null) return;
    const afterEvery = Math.max(1, Number.parseInt(stepStr, 10) || 1);
    const dest = await save({
      title: "Save PDF with Blank Note Pages",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_notes.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary(`Losslessly inserting blank pages (every ${afterEvery})...`);
    try {
      const [pages, bytes] = await invoke<[number, number]>("insert_blank_pdf_pages", {
        path: item.path,
        outputPath: dest,
        afterEvery,
      });
      setBatchSummary(
        `Created ${pages}-page PDF with blank note sheets (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Insert blank pages failed: ${String(err)}`);
    }
  }, []);

  const handleAddPdfCover = useCallback(async (item: QueueItem) => {
    const title = window.prompt("Cover page title:", item.fileName.replace(/\.pdf$/i, ""));
    if (!title || !title.trim()) return;
    const subtitle = window.prompt("Optional subtitle (leave empty to skip):", "") ?? "";
    const author = window.prompt("Optional author / date footer (leave empty to skip):", "") ?? "";
    const dest = await save({
      title: "Save PDF with Cover Page",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_cover.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Generating vector cover page...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("add_pdf_cover_page", {
        path: item.path,
        outputPath: dest,
        title: title.trim(),
        subtitle: subtitle.trim() || null,
        author: author.trim() || null,
      });
      setBatchSummary(
        `Added cover page (${pages} total pages, ${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Cover page failed: ${String(err)}`);
    }
  }, []);

  const handlePdfLongImage = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Export PDF as Single Long Scrolling Image",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_long.png"),
      filters: [
        { name: "PNG Image", extensions: ["png"] },
        { name: "WebP Image", extensions: ["webp"] },
        { name: "JPEG Image", extensions: ["jpg"] },
      ],
    });
    if (!dest) return;

    setBatchSummary("Rendering PDF pages into a single long image...");
    try {
      const [pages, w, h, bytes] = await invoke<[number, number, number, number]>(
        "convert_pdf_to_long_image",
        {
          path: item.path,
          outputPath: dest,
          dpi: settings.pdf.dpi,
          gapPx: 16,
        }
      );
      setBatchSummary(
        `Exported ${pages}-page PDF as ${w}x${h} image (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF long image failed: ${String(err)}`);
    }
  }, [settings.pdf.dpi]);

  const handleCompareVideos = useCallback(async () => {
    const vids = items.filter((i) => i.mediaKind === "video");
    if (vids.length < 2) {
      setBatchSummary("Add at least 2 videos to create a Before / After comparison.");
      return;
    }
    const orient = window.prompt(
      "Layout: 'side' (side-by-side) or 'vertical' (top-and-bottom):",
      "side"
    );
    if (orient === null) return;
    const vertical = orient.trim().toLowerCase().startsWith("v");
    const dest = await save({
      title: "Save Before / After Comparison Video",
      defaultPath: "wandel_compare.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary("Compositing Before / After comparison video...");
    try {
      const bytes = await invoke<number>("create_comparison_video", {
        firstPath: vids[0].path,
        secondPath: vids[1].path,
        outputPath: dest,
        vertical,
      });
      setBatchSummary(
        `Created ${vertical ? "vertical" : "side-by-side"} comparison video (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Video comparison failed: ${String(err)}`);
    }
  }, [items]);

  const handlePipVideos = useCallback(async () => {
    const vids = items.filter((i) => i.mediaKind === "video");
    if (vids.length < 2) {
      setBatchSummary("Add at least 2 videos to create a Picture-in-Picture overlay.");
      return;
    }
    const pos = window.prompt(
      "Overlay corner: bottom_right, bottom_left, top_right, or top_left:",
      "bottom_right"
    );
    if (pos === null) return;
    const scaleRaw = window.prompt("Overlay width % of main video (10 to 60):", "28");
    if (scaleRaw === null) return;
    const scalePercent = Math.max(10, Math.min(60, Number.parseInt(scaleRaw, 10) || 28));
    const dest = await save({
      title: "Save Picture-in-Picture Video",
      defaultPath: "wandel_pip.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary("Compositing Picture-in-Picture video...");
    try {
      const bytes = await invoke<number>("create_pip_video", {
        mainPath: vids[0].path,
        overlayPath: vids[1].path,
        outputPath: dest,
        position: pos.trim() || "bottom_right",
        scalePercent,
        marginPx: 24,
      });
      setBatchSummary(
        `Created Picture-in-Picture video (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PiP video failed: ${String(err)}`);
    }
  }, [items]);

  const handleScanPdfQr = useCallback(async (item: QueueItem) => {
    setBatchSummary(`Scanning all pages of ${item.fileName} for QR codes...`);
    try {
      const hits = await invoke<PdfQrHit[]>("scan_pdf_qr_codes", {
        path: item.path,
        dpi: Math.max(150, settings.pdf.dpi),
      });
      if (hits.length === 0) {
        setBatchSummary(`No QR codes found in ${item.fileName}.`);
        return;
      }
      const lines = hits.map((h) => `Page ${h.page} [${h.kind}]: ${h.content}`);
      setBatchSummary(`Found ${hits.length} QR code(s) in ${item.fileName}: ${lines[0]}`);
      try {
        await navigator.clipboard.writeText(lines.join("\n"));
      } catch {
        // Clipboard permission is optional.
      }
      window.alert(`Found ${hits.length} QR code(s) in ${item.fileName} (copied to clipboard):\n\n${lines.join("\n")}`);
    } catch (err) {
      setBatchSummary(`PDF QR scan failed: ${String(err)}`);
    }
  }, [settings.pdf.dpi]);

  const handleVideoGrid = useCallback(async () => {
    const vids = items.filter((i) => i.mediaKind === "video").slice(0, 4);
    if (vids.length < 2) {
      setBatchSummary("Add 2 to 4 videos to create a 2x2 Multi-Cam Video Grid.");
      return;
    }
    const dest = await save({
      title: "Save 2x2 Multi-Cam Video Grid",
      defaultPath: "wandel_grid.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary(`Compositing ${vids.length} videos into a synchronized grid...`);
    try {
      const bytes = await invoke<number>("create_video_grid", {
        paths: vids.map((v) => v.path),
        outputPath: dest,
        tileWidth: 640,
        tileHeight: 360,
      });
      setBatchSummary(
        `Created ${vids.length}-clip video grid (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Video grid failed: ${String(err)}`);
    }
  }, [items]);

  const handleComparePdfs = useCallback(async () => {
    const pdfs = items.filter((i) => i.mediaKind === "pdf");
    if (pdfs.length < 2) {
      setBatchSummary("Add at least 2 PDFs to run an offline Visual PDF Diff.");
      return;
    }
    const dest = await save({
      title: "Save Visual PDF Diff",
      defaultPath: "wandel_pdf_diff.pdf",
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Comparing PDFs page-by-page offline...");
    try {
      const res = await invoke<PdfDiffResult>("compare_pdfs", {
        firstPath: pdfs[0].path,
        secondPath: pdfs[1].path,
        outputPath: dest,
        dpi: settings.pdf.dpi,
        threshold: 12,
      });
      setBatchSummary(
        `PDF Diff: ${res.changedPages}/${res.pages.length} page(s) changed (max ${res.maxDiffPercent.toFixed(2)}% diff, ${(res.outputBytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Visual PDF diff failed: ${String(err)}`);
    }
  }, [items, settings.pdf.dpi]);

  const handleCrossfadeVideos = useCallback(async () => {
    const vids = items.filter((i) => i.mediaKind === "video");
    if (vids.length < 2) {
      setBatchSummary("Add at least 2 videos to crossfade-merge.");
      return;
    }
    const transition = window.prompt(
      "Transition style (fade, dissolve, wipeleft, wiperight, slideleft, circleopen, smoothleft):",
      "fade"
    );
    if (transition === null) return;
    const dest = await save({
      title: "Save Crossfade Merged Video",
      defaultPath: "wandel_xfade.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary(`Crossfade-merging ${vids.length} clips (${transition.trim() || "fade"})...`);
    try {
      const bytes = await invoke<number>("create_crossfade_video", {
        paths: vids.map((v) => v.path),
        outputPath: dest,
        transition: transition.trim() || "fade",
        durationSecs: 0.75,
        width: 1280,
        height: 720,
      });
      setBatchSummary(
        `Crossfade-merged ${vids.length} clips (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Crossfade merge failed: ${String(err)}`);
    }
  }, [items]);

  const handleRedactPdf = useCallback(async (item: QueueItem) => {
    const boxRaw = window.prompt(
      "Normalized redaction box x,y,w,h (0.0 to 1.0, e.g. 0.1,0.15,0.6,0.08):",
      "0.1,0.15,0.6,0.08"
    );
    if (!boxRaw) return;
    const parts = boxRaw.split(",").map((s) => Number.parseFloat(s.trim()));
    if (parts.length !== 4 || parts.some((n) => !Number.isFinite(n))) {
      setBatchSummary("Invalid redaction box. Enter 4 comma-separated numbers: x,y,w,h");
      return;
    }
    const pagesSpec = window.prompt("Pages to redact (e.g. '1-2' or leave blank for all):", "");
    if (pagesSpec === null) return;
    const dest = await save({
      title: "Save Irreversibly Redacted PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_redacted.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Redacting PDF region(s) irreversibly...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("redact_pdf_boxes", {
        path: item.path,
        outputPath: dest,
        boxes: [{ x: parts[0], y: parts[1], width: parts[2], height: parts[3] }],
        pagesSpec: pagesSpec.trim(),
        dpi: Math.max(150, settings.pdf.dpi),
      });
      setBatchSummary(
        `Irreversibly redacted ${pages} page(s) (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF redaction failed: ${String(err)}`);
    }
  }, [settings.pdf.dpi]);

  const handleCreateTitleCard = useCallback(async () => {
    const title = window.prompt("Title card heading:", "Episode 01");
    if (!title || !title.trim()) return;
    const subtitle = window.prompt("Optional subtitle (leave blank for none):", "");
    if (subtitle === null) return;
    const durRaw = window.prompt("Duration in seconds (1 to 30):", "3.5");
    if (durRaw === null) return;
    const durationSecs = Math.max(1, Math.min(30, Number.parseFloat(durRaw) || 3.5));
    const dest = await save({
      title: "Save Intro / Outro Title Card MP4",
      defaultPath: "wandel_title_card.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary("Rendering fade-in/fade-out Title Card MP4...");
    try {
      const bytes = await invoke<number>("create_title_card_video", {
        title: title.trim(),
        subtitle: subtitle.trim() || null,
        bgHex: "#0f172a",
        accentHex: "#6366f1",
        durationSecs,
        width: 1280,
        height: 720,
        outputPath: dest,
      });
      setBatchSummary(`Created title card MP4 (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Title card failed: ${String(err)}`);
    }
  }, []);

  const handleExtractPdfLinks = useCallback(async (item: QueueItem) => {
    setBatchSummary(`Extracting links & URLs from ${item.fileName}...`);
    try {
      const hits = await invoke<PdfLinkHit[]>("extract_pdf_links", {
        path: item.path,
      });
      if (hits.length === 0) {
        setBatchSummary(`No hyperlinks or URLs found in ${item.fileName}.`);
        return;
      }
      const lines = hits.map((h) => `Page ${h.page} [${h.source}]: ${h.url}`);
      setBatchSummary(`Found ${hits.length} link(s) in ${item.fileName} (copied to clipboard).`);
      try {
        await navigator.clipboard.writeText(hits.map((h) => h.url).join("\n"));
      } catch {
        // Clipboard access is optional.
      }
      window.alert(
        `Found ${hits.length} link(s) in ${item.fileName} (URLs copied to clipboard):\n\n${lines.join("\n")}`
      );
    } catch (err) {
      setBatchSummary(`PDF link extraction failed: ${String(err)}`);
    }
  }, []);

  const handleExtractPdfBookmarks = useCallback(async (item: QueueItem) => {
    setBatchSummary(`Extracting bookmarks from ${item.fileName}...`);
    try {
      const bms = await invoke<PdfBookmark[]>("extract_pdf_bookmarks", {
        path: item.path,
      });
      if (bms.length === 0) {
        setBatchSummary(`No Table of Contents bookmarks found in ${item.fileName}.`);
        return;
      }
      const lines = bms.map((b) => `${"  ".repeat(b.level)}${b.page}:${b.title}`);
      setBatchSummary(`Found ${bms.length} bookmark(s) in ${item.fileName} (copied to clipboard).`);
      try {
        await navigator.clipboard.writeText(lines.join("\n"));
      } catch {
        // Optional clipboard access.
      }
      window.alert(`Bookmarks in ${item.fileName} (copied to clipboard):\n\n${lines.join("\n")}`);
    } catch (err) {
      setBatchSummary(`Extract PDF bookmarks failed: ${String(err)}`);
    }
  }, []);

  const handleSetPdfBookmarks = useCallback(async (item: QueueItem) => {
    const raw = window.prompt(
      "Enter bookmarks separated by semicolons as page:Title (e.g. 1:Intro; 3:Chapter 1; 7:Appendix):",
      "1:Introduction; 2:Main Section"
    );
    if (!raw || !raw.trim()) return;
    const bookmarks: PdfBookmark[] = [];
    for (const part of raw.split(";")) {
      const idx = part.indexOf(":");
      if (idx <= 0) continue;
      const page = Number.parseInt(part.slice(0, idx).trim(), 10);
      const title = part.slice(idx + 1).trim();
      if (Number.isFinite(page) && page >= 1 && title) {
        bookmarks.push({ level: 0, page, title });
      }
    }
    if (bookmarks.length === 0) return;
    const dest = await save({
      title: "Save Bookmarked PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_bookmarked.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;
    setBatchSummary("Writing lossless PDF Table of Contents bookmarks...");
    try {
      const [count, bytes] = await invoke<[number, number]>("set_pdf_bookmarks", {
        path: item.path,
        outputPath: dest,
        bookmarks,
      });
      setBatchSummary(`Wrote ${count} PDF bookmark(s) (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Set PDF bookmarks failed: ${String(err)}`);
    }
  }, []);

  const handleDarkModePdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Dark-Mode PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_dark.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Converting PDF to Dark Mode...");
    try {
      const bytes = await invoke<number>("convert_pdf_dark_mode", {
        path: item.path,
        outputPath: dest,
        dpi: 150,
      });
      setBatchSummary(`Saved Dark-Mode PDF (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Dark-mode PDF failed: ${String(err)}`);
    }
  }, []);

  const handleExtractPoster = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Video Poster Frame",
      defaultPath: item.fileName.replace(/\.[^.]+$/, "_poster.jpg"),
      filters: [{ name: "JPEG Image", extensions: ["jpg", "jpeg"] }],
    });
    if (!dest) return;

    const ts = item.durationSecs && item.durationSecs > 2 ? Math.min(2.0, item.durationSecs * 0.2) : 0.2;
    setBatchSummary("Extracting crisp video poster frame...");
    try {
      const bytes = await invoke<number>("extract_video_poster", {
        path: item.path,
        outputPath: dest,
        timestampSecs: ts,
      });
      setBatchSummary(`Saved video poster (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Poster extraction failed: ${String(err)}`);
    }
  }, []);

  const handleExtractPdfText = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Extracted PDF Text",
      defaultPath: item.fileName.replace(/\.pdf$/i, ".txt"),
      filters: [{ name: "Text File", extensions: ["txt"] }],
    });
    if (!dest) return;

    setBatchSummary("Extracting text from PDF...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("export_pdf_text_file", {
        path: item.path,
        outputPath: dest,
      });
      setBatchSummary(
        `Extracted text from ${pages} page(s) (${(bytes / 1024).toFixed(1)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF text extraction failed: ${String(err)}`);
    }
  }, []);

  const handleReversePdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Reversed PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_reversed.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Reversing PDF page order...");
    try {
      const bytes = await invoke<number>("reorder_pdf_pages", {
        path: item.path,
        pageSpec: "reverse",
        outputPath: dest,
      });
      setBatchSummary(`Reversed PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF reverse failed: ${String(err)}`);
    }
  }, []);

  const handleCropPdfMargins = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Margin-Cropped PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_cropped.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Auto-cropping white PDF margins...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("crop_pdf_margins", {
        path: item.path,
        outputPath: dest,
        marginPt: 18,
      });
      setBatchSummary(
        `Cropped margins on ${pages} page(s) (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF margin crop failed: ${String(err)}`);
    }
  }, []);

  const handleScrubPdf = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Metadata-Cleaned PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_clean.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Scrubbing PDF metadata...");
    try {
      const bytes = await invoke<number>("scrub_pdf_metadata", {
        path: item.path,
        outputPath: dest,
      });
      setBatchSummary(`Cleaned PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF scrub failed: ${String(err)}`);
    }
  }, []);

  const handleSplitMedia = useCallback(async (item: QueueItem) => {
    const secsStr = window.prompt(
      `Segment duration in seconds for ${item.fileName} (e.g. 60):`,
      "60"
    );
    if (!secsStr) return;
    const secs = Number(secsStr);
    if (!Number.isFinite(secs) || secs <= 0) return;

    const dir = await open({
      multiple: false,
      directory: true,
      title: "Select folder for split media chunks",
    });
    if (typeof dir !== "string") return;

    setBatchSummary(`Splitting into ${secs}s chunks...`);
    try {
      const parts = await invoke<string[]>("split_media_segments", {
        path: item.path,
        outputDir: dir,
        segmentSecs: secs,
      });
      setBatchSummary(`Split into ${parts.length} chunk(s)!`);
      if (parts[0]) await revealItemInDir(parts[0]);
    } catch (err) {
      setBatchSummary(`Media split failed: ${String(err)}`);
    }
  }, []);

  const handleExportCsv = useCallback(() => {
    const esc = (v: string | number | undefined) =>
      `"${String(v ?? "").replace(/"/g, '""')}"`;
    const rows = [
      ["File", "Source", "Input Bytes", "Output Bytes", "Savings %", "Duration ms", "Status", "Output Path"].join(","),
      ...items.map((i) => {
        const saved =
          i.outputBytes != null && i.sizeBytes > 0
            ? Math.round((1 - i.outputBytes / i.sizeBytes) * 100)
            : "";
        return [
          esc(i.fileName),
          esc(i.sourceFormat),
          i.sizeBytes,
          i.outputBytes ?? "",
          saved,
          i.durationMs ?? "",
          esc(i.status),
          esc(i.outputPath ?? ""),
        ].join(",");
      }),
    ].join("\n");

    const blob = new Blob([rows], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `wandel-report-${new Date().toISOString().slice(0, 10)}.csv`;
    a.click();
    URL.revokeObjectURL(url);
    setBatchSummary("Exported batch CSV report");
  }, [items]);

  const handleCreateSpriteSheet = useCallback(async () => {
    const imagePaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imagePaths.length < 2) return;

    const dest = await save({
      title: "Save Sprite Sheet (+ CSS Map)",
      defaultPath: "wandel_sprites.png",
      filters: [{ name: "Images", extensions: ["png", "webp"] }],
    });
    if (!dest) return;

    setBatchSummary("Packing sprite sheet & CSS map...");
    try {
      const ext = dest.split(".").pop()?.toLowerCase();
      const fmt: ImageFormat = ext === "webp" ? "webp" : "png";
      const res = await invoke<SpriteSheetResult>("create_sprite_sheet", {
        paths: imagePaths,
        outputPath: dest,
        paddingPx: 4,
        settings: { ...settings.image, format: fmt },
      });
      void navigator.clipboard.writeText(res.cssSnippet);
      setBatchSummary(
        `Packed ${res.count} sprites (${res.width}×${res.height}) & copied CSS!`
      );
      await revealItemInDir(res.imagePath);
    } catch (err) {
      setBatchSummary(`Sprite sheet failed: ${String(err)}`);
    }
  }, [items, settings.image]);

  const handleExtractPdfImages = useCallback(async (item: QueueItem) => {
    const dir = await open({
      multiple: false,
      directory: true,
      title: "Select folder for extracted PDF images",
    });
    if (typeof dir !== "string") return;

    setBatchSummary("Extracting embedded images from PDF...");
    try {
      const files = await invoke<string[]>("extract_pdf_images", {
        path: item.path,
        outputDir: dir,
      });
      setBatchSummary(`Extracted ${files.length} embedded image(s)!`);
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setBatchSummary(`PDF image extract failed: ${String(err)}`);
    }
  }, []);

  const handlePodcastVideo = useCallback(async (item: QueueItem) => {
    const cover = await open({
      multiple: false,
      directory: false,
      title: "Select cover art image (PNG / JPG / WebP)",
      filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] }],
    });
    if (typeof cover !== "string") return;

    const dest = await save({
      title: "Save Audiogram / Podcast MP4",
      defaultPath: item.fileName.replace(/\.[^.]+$/, "_video.mp4"),
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary("Creating Cover + Audio MP4 video...");
    try {
      const bytes = await invoke<number>("create_podcast_video", {
        audioPath: item.path,
        coverImage: cover,
        outputPath: dest,
        width: 1280,
        height: 720,
      });
      setBatchSummary(
        `Created MP4 video (${(bytes / (1024 * 1024)).toFixed(1)} MB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Podcast video failed: ${String(err)}`);
    }
  }, []);

  const handleCreateSlideshow = useCallback(async () => {
    const imagePaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imagePaths.length < 2) return;

    const secsStr = window.prompt("Seconds per slide (0.5 - 30):", "3");
    if (!secsStr) return;
    const secs = Number(secsStr);
    if (!Number.isFinite(secs) || secs <= 0) return;

    const dest = await save({
      title: "Save Slideshow MP4",
      defaultPath: "wandel_slideshow.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary(`Creating slideshow (${imagePaths.length} slides)...`);
    try {
      const bytes = await invoke<number>("create_slideshow_video", {
        paths: imagePaths,
        outputPath: dest,
        secsPerSlide: secs,
        width: 1920,
        height: 1080,
        audioPath: settings.video.replaceAudioPath,
      });
      setBatchSummary(
        `Created slideshow (${(bytes / (1024 * 1024)).toFixed(1)} MB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Slideshow failed: ${String(err)}`);
    }
  }, [items, settings.video.replaceAudioPath]);

  const handleSliceImage = useCallback(
    async (item: QueueItem) => {
      const spec = window.prompt(
        `Enter grid dimensions (cols x rows) to slice ${item.fileName} (e.g. 3x1 or 3x3):`,
        "3x1"
      );
      if (!spec) return;
      const parts = spec.toLowerCase().split(/[x×,]/).map((s) => Number(s.trim()));
      const cols = parts[0];
      const rows = parts[1] ?? 1;
      if (!Number.isFinite(cols) || !Number.isFinite(rows) || cols < 1 || rows < 1) return;

      const dir = await open({
        multiple: false,
        directory: true,
        title: "Select folder for sliced image tiles",
      });
      if (typeof dir !== "string") return;

      setBatchSummary(`Slicing image into ${cols}×${rows} tiles...`);
      try {
        const files = await invoke<string[]>("split_image_grid", {
          path: item.path,
          outputDir: dir,
          cols,
          rows,
          settings: item.overrideImageFormat
            ? { ...settings.image, format: item.overrideImageFormat }
            : settings.image,
        });
        setBatchSummary(`Sliced into ${files.length} tiles!`);
        if (files[0]) await revealItemInDir(files[0]);
      } catch (err) {
        setBatchSummary(`Image slice failed: ${String(err)}`);
      }
    },
    [settings.image]
  );

  const handleNumberPdf = useCallback(async (item: QueueItem) => {
    const fmt = window.prompt(
      `Page number format for ${item.fileName} ({n} = page, {total} = total pages):`,
      "{n} / {total}"
    );
    if (!fmt || !fmt.trim()) return;

    const dest = await save({
      title: "Save Numbered PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_numbered.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Adding page numbers to PDF...");
    try {
      const bytes = await invoke<number>("number_pdf_pages", {
        path: item.path,
        outputPath: dest,
        formatTemplate: fmt.trim(),
      });
      setBatchSummary(`Numbered PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF numbering failed: ${String(err)}`);
    }
  }, []);

  const handleStampPdf = useCallback(async (item: QueueItem) => {
    const text = window.prompt(
      `Enter watermark stamp text for ${item.fileName}:`,
      "CONFIDENTIAL"
    );
    if (!text || !text.trim()) return;

    const dest = await save({
      title: "Save Stamped PDF",
      defaultPath: item.fileName.replace(/\.pdf$/i, "_stamped.pdf"),
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary(`Stamping PDF ("${text.trim()}")...`);
    try {
      const bytes = await invoke<number>("stamp_pdf_text", {
        path: item.path,
        outputPath: dest,
        text: text.trim(),
      });
      setBatchSummary(`Stamped PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF stamp failed: ${String(err)}`);
    }
  }, []);

  const handlePixelDiff = useCallback(async () => {
    const imagePaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imagePaths.length < 2) return;

    const dest = await save({
      title: "Save Visual Pixel Diff PNG",
      defaultPath: "wandel_diff.png",
      filters: [{ name: "PNG Image", extensions: ["png"] }],
    });
    if (!dest) return;

    setBatchSummary("Computing visual pixel diff...");
    try {
      const res = await invoke<{
        outputPath: string;
        width: number;
        height: number;
        changedPixels: number;
        totalPixels: number;
        diffPercent: number;
      }>("create_pixel_diff", {
        firstPath: imagePaths[0],
        secondPath: imagePaths[1],
        outputPath: dest,
        threshold: 10,
      });
      setBatchSummary(
        `Pixel diff: ${res.changedPixels.toLocaleString()} px changed (${res.diffPercent.toFixed(2)}%)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Pixel diff failed: ${String(err)}`);
    }
  }, [items]);

  const handleInterleavePdfs = useCallback(async () => {
    const pdfPaths = items
      .filter((i) => i.mediaKind === "pdf")
      .map((i) => i.path);
    if (pdfPaths.length < 2) return;

    const reverseEven = window.confirm(
      "Reverse the even pages PDF? Click OK for standard single-sided duplex scans, or Cancel to keep even pages in forward order."
    );
    const dest = await save({
      title: "Save Interleaved Duplex PDF",
      defaultPath: "wandel_interleaved.pdf",
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Interleaving odd and even PDFs...");
    try {
      const [pages, bytes] = await invoke<[number, number]>("interleave_pdfs", {
        oddPath: pdfPaths[0],
        evenPath: pdfPaths[1],
        reverseEven,
        outputPath: dest,
      });
      setBatchSummary(
        `Interleaved ${pages} page(s) (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF interleave failed: ${String(err)}`);
    }
  }, [items]);

  const handleCompareImages = useCallback(async () => {
    const imagePaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imagePaths.length < 2) return;

    const dest = await save({
      title: "Save Before/After Comparison Collage",
      defaultPath: "wandel_compare.png",
      filters: [{ name: "Images", extensions: ["png", "jpg", "webp"] }],
    });
    if (!dest) return;

    setBatchSummary("Creating Before/After comparison collage...");
    try {
      const ext = dest.split(".").pop()?.toLowerCase();
      const fmt: ImageFormat =
        ext === "jpg" || ext === "jpeg"
          ? "jpg"
          : ext === "webp"
          ? "webp"
          : "png";
      const bytes = await invoke<number>("create_comparison_image", {
        firstPath: imagePaths[0],
        secondPath: imagePaths[1],
        outputPath: dest,
        options: {
          vertical: false,
          gapPx: 8,
          backgroundHex: "#18181b",
          leftLabel: "Before",
          rightLabel: "After",
        },
        settings: { ...settings.image, format: fmt },
      });
      setBatchSummary(`Created comparison collage (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Compare failed: ${String(err)}`);
    }
  }, [items, settings.image]);

  const handleExtractFrames = useCallback(async (item: QueueItem) => {
    const fpsStr = window.prompt(
      `Frames per second to extract from ${item.fileName} (e.g. 1, 2, or 0.5):`,
      "1"
    );
    if (!fpsStr) return;
    const fps = Number(fpsStr);
    if (!Number.isFinite(fps) || fps <= 0) return;

    const dir = await open({
      multiple: false,
      directory: true,
      title: "Select folder for extracted video frames",
    });
    if (typeof dir !== "string") return;

    setBatchSummary(`Extracting frames at ${fps} fps...`);
    try {
      const files = await invoke<string[]>("extract_video_frames", {
        path: item.path,
        outputDir: dir,
        fps,
        formatExt: "png",
      });
      setBatchSummary(`Extracted ${files.length} frame(s)!`);
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setBatchSummary(`Frame extraction failed: ${String(err)}`);
    }
  }, []);

  const handleAudioWaveform = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: "Save Audio Waveform PNG",
      defaultPath: item.fileName.replace(/\.[^.]+$/, "_waveform.png"),
      filters: [{ name: "PNG Image", extensions: ["png"] }],
    });
    if (!dest) return;

    setBatchSummary("Generating audio waveform PNG...");
    try {
      const bytes = await invoke<number>("create_audio_waveform", {
        path: item.path,
        outputPath: dest,
        width: 1200,
        height: 320,
        colorHex: "#6366f1",
        bgHex: "#18181b",
      });
      setBatchSummary(`Generated waveform PNG (${(bytes / 1024).toFixed(0)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Waveform failed: ${String(err)}`);
    }
  }, []);

  const handleCreateGrid = useCallback(async () => {
    const imagePaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imagePaths.length < 2) return;

    const showLabels = window.confirm(
      "Include filename labels beneath each tile in the contact sheet? Click OK for labeled tiles, or Cancel for clean tiles."
    );

    const dest = await save({
      title: "Save Contact Sheet / Grid Collage",
      defaultPath: "wandel_grid.png",
      filters: [
        { name: "Images", extensions: ["png", "jpg", "webp"] },
      ],
    });
    if (!dest) return;

    setBatchSummary("Creating contact sheet grid...");
    try {
      const ext = dest.split(".").pop()?.toLowerCase();
      const fmt: ImageFormat =
        ext === "jpg" || ext === "jpeg"
          ? "jpg"
          : ext === "webp"
          ? "webp"
          : "png";
      const bytes = await invoke<number>("create_contact_sheet", {
        paths: imagePaths,
        outputPath: dest,
        options: {
          columns: 0,
          cellSize: 400,
          gapPx: 16,
          backgroundHex: settings.image.backgroundHex ?? "#18181b",
          showLabels,
        },
        settings: { ...settings.image, format: fmt },
      });
      setBatchSummary(
        `Created grid (${imagePaths.length} images, ${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Grid failed: ${String(err)}`);
    }
  }, [items, settings.image]);

  const handleMergeVideos = useCallback(async () => {
    const videoPaths = items
      .filter((i) => i.mediaKind === "video")
      .map((i) => i.path);
    if (videoPaths.length < 2) return;

    const dest = await save({
      title: "Save Merged Video",
      defaultPath: "wandel_merged.mp4",
      filters: [{ name: "MP4 Video", extensions: ["mp4"] }],
    });
    if (!dest) return;

    setBatchSummary("Merging videos...");
    try {
      const bytes = await invoke<number>("merge_videos", {
        paths: videoPaths,
        outputPath: dest,
        settings: settings.video,
      });
      setBatchSummary(
        `Merged ${videoPaths.length} videos (${(bytes / (1024 * 1024)).toFixed(1)} MB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Video merge failed: ${String(err)}`);
    }
  }, [items, settings.video]);

  const handleMergePdfs = useCallback(async () => {
    const pdfPaths = items
      .filter((i) => i.mediaKind === "pdf")
      .map((i) => i.path);
    if (pdfPaths.length < 2) return;

    const dest = await save({
      title: "Save Merged PDF",
      defaultPath: "wandel_combined.pdf",
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;

    setBatchSummary("Merging PDFs...");
    try {
      const bytes = await invoke<number>("merge_pdfs", {
        paths: pdfPaths,
        outputPath: dest,
      });
      setBatchSummary(
        `Merged ${pdfPaths.length} PDFs (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`PDF merge failed: ${String(err)}`);
    }
  }, [items]);

  const handleRotatePdf = useCallback(
    async (item: QueueItem) => {
      const dest = await save({
        title: `Save Rotated PDF (90° CW)`,
        defaultPath: item.fileName.replace(/\.pdf$/i, "_rotated.pdf"),
        filters: [{ name: "PDF Document", extensions: ["pdf"] }],
      });
      if (!dest) return;

      const pageSpec = settings.pdf.pageRange.trim() || null;
      setBatchSummary("Rotating PDF pages 90°...");
      try {
        const bytes = await invoke<number>("rotate_pdf_pages", {
          path: item.path,
          outputPath: dest,
          degrees: 90,
          pageSpec,
        });
        setBatchSummary(`Rotated PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
        await revealItemInDir(dest);
      } catch (err) {
        setBatchSummary(`PDF rotate failed: ${String(err)}`);
      }
    },
    [settings.pdf.pageRange]
  );

  const handleReorderPdf = useCallback(
    async (item: QueueItem) => {
      const defaultSpec =
        settings.pdf.pageRange.trim() ||
        (item.pageCount && item.pageCount > 1 ? `${item.pageCount}-1` : "1");
      const spec = window.prompt(
        `Enter ordered page list for ${item.fileName} (e.g. "3,1-2" or "2-5"):`,
        defaultSpec
      );
      if (!spec || !spec.trim()) return;

      const dest = await save({
        title: `Save Reordered PDF`,
        defaultPath: item.fileName.replace(/\.pdf$/i, "_reordered.pdf"),
        filters: [{ name: "PDF Document", extensions: ["pdf"] }],
      });
      if (!dest) return;

      setBatchSummary(`Reordering PDF pages (${spec.trim()})...`);
      try {
        const bytes = await invoke<number>("reorder_pdf_pages", {
          path: item.path,
          outputPath: dest,
          pageSpec: spec.trim(),
        });
        setBatchSummary(`Reordered PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
        await revealItemInDir(dest);
      } catch (err) {
        setBatchSummary(`PDF reorder failed: ${String(err)}`);
      }
    },
    [settings.pdf.pageRange]
  );

  const handleSplitPdf = useCallback(
    async (item: QueueItem) => {
      const range = settings.pdf.pageRange.trim() || "1";
      const dest = await save({
        title: `Extract Pages (${range}) from ${item.fileName}`,
        defaultPath: item.fileName.replace(/\.pdf$/i, `_pages_${range.replace(/[^0-9a-zA-Z_-]/g, "_")}.pdf`),
        filters: [{ name: "PDF Document", extensions: ["pdf"] }],
      });
      if (!dest) return;

      setBatchSummary(`Extracting pages (${range})...`);
      try {
        const bytes = await invoke<number>("split_pdf", {
          path: item.path,
          pageRange: range,
          outputPath: dest,
        });
        setBatchSummary(`Split PDF saved (${(bytes / 1024).toFixed(0)} KB)`);
        await revealItemInDir(dest);
      } catch (err) {
        setBatchSummary(`PDF split failed: ${String(err)}`);
      }
    },
    [settings.pdf.pageRange]
  );

  const handleFindDuplicates = useCallback(async () => {
    const imgPaths = items
      .filter((i) => i.mediaKind === "image")
      .map((i) => i.path);
    if (imgPaths.length < 2) return;

    setBatchSummary("Scanning for duplicate images...");
    try {
      const groups = await invoke<DuplicateGroup[]>("find_duplicate_images", {
        paths: imgPaths,
        maxHamming: 5,
      });
      const dupPaths = new Set(groups.flatMap((g) => g.duplicates));
      if (dupPaths.size === 0) {
        setBatchSummary("No duplicate images found!");
      } else {
        setItems((prev) => prev.filter((i) => !dupPaths.has(i.path)));
        setBatchSummary(
          `Removed ${dupPaths.size} duplicate image(s) from queue`
        );
      }
    } catch (err) {
      setBatchSummary(`Dedupe failed: ${String(err)}`);
    }
  }, [items]);

  const handleCompressPdf = useCallback(
    async (item: QueueItem) => {
      const dest = await save({
        title: `Save Compressed PDF`,
        defaultPath: item.fileName.replace(/\.pdf$/i, "_compressed.pdf"),
        filters: [{ name: "PDF Document", extensions: ["pdf"] }],
      });
      if (!dest) return;

      setBatchSummary("Compressing PDF...");
      try {
        const bytes = await invoke<number>("compress_pdf", {
          path: item.path,
          outputPath: dest,
          dpi: settings.pdf.dpi,
          quality: settings.image.quality,
        });
        const pct =
          item.sizeBytes > 0
            ? Math.round((1 - bytes / item.sizeBytes) * 100)
            : 0;
        setBatchSummary(
          `Compressed PDF (${(bytes / 1024).toFixed(0)} KB${pct > 0 ? `, -${pct}%` : ""})`
        );
        await revealItemInDir(dest);
      } catch (err) {
        setBatchSummary(`PDF compress failed: ${String(err)}`);
      }
    },
    [settings.pdf.dpi, settings.image.quality]
  );

  const handleMergeAudio = useCallback(async () => {
    const audioPaths = items
      .filter((i) => i.mediaKind === "audio")
      .map((i) => i.path);
    if (audioPaths.length < 2) return;

    const dest = await save({
      title: "Save Merged Audio",
      defaultPath: "wandel_merged.mp3",
      filters: [{ name: "Audio", extensions: ["mp3", "m4a", "ogg", "wav", "flac"] }],
    });
    if (!dest) return;

    setBatchSummary("Merging audio tracks...");
    try {
      const bytes = await invoke<number>("merge_audio", {
        paths: audioPaths,
        outputPath: dest,
        settings: settings.video,
      });
      setBatchSummary(
        `Merged ${audioPaths.length} audio tracks (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Audio merge failed: ${String(err)}`);
    }
  }, [items, settings.video]);

  const handleCreateStoryboard = useCallback(async (item: QueueItem) => {
    const dest = await save({
      title: `Save 3×3 Video Storyboard`,
      defaultPath: item.fileName.replace(/\.[^.]+$/, "_storyboard.png"),
      filters: [{ name: "Images", extensions: ["png", "jpg", "webp"] }],
    });
    if (!dest) return;

    setBatchSummary("Generating 3×3 video storyboard...");
    try {
      const bytes = await invoke<number>("create_video_storyboard", {
        path: item.path,
        outputPath: dest,
        frameCount: 9,
        columns: 3,
      });
      setBatchSummary(
        `Created video storyboard (${(bytes / 1024).toFixed(0)} KB)`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setBatchSummary(`Storyboard failed: ${String(err)}`);
    }
  }, []);

  const handleRequeueOutputs = useCallback(async () => {
    const outputPaths = items
      .filter((i) => i.status === "completed" && i.outputPath)
      .map((i) => i.outputPath as string);
    if (outputPaths.length === 0) return;
    setItems([]);
    await addPaths(outputPaths);
    setBatchSummary(`Loaded ${outputPaths.length} output file(s) into queue`);
  }, [items, addPaths]);

  const handleGenerateResponsiveSet = useCallback(
    async (item: QueueItem) => {
      const dir = await open({
        multiple: false,
        directory: true,
        title: "Select folder for Responsive Web srcset bundle",
      });
      if (typeof dir !== "string") return;
      setBatchSummary("Generating responsive srcset bundle...");
      try {
        const res = await invoke<ResponsiveSetResult>("generate_responsive_set", {
          path: item.path,
          outputDir: dir,
          settings: item.overrideImageFormat
            ? { ...settings.image, format: item.overrideImageFormat }
            : settings.image,
        });
        void navigator.clipboard.writeText(res.htmlSnippet);
        setBatchSummary(
          `Generated ${res.files.length} srcset files & copied HTML snippet!`
        );
        if (res.files[0]) await revealItemInDir(res.files[0]);
      } catch (err) {
        setBatchSummary(`Responsive set failed: ${String(err)}`);
      }
    },
    [settings.image]
  );

  const handleResetSettings = useCallback(() => {
    setSettings(DEFAULT_SETTINGS);
    setActivePreset(null);
    setBatchSummary("Settings reset to defaults");
  }, []);

  const handlePickSubtitle = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select subtitle file (.srt / .vtt)",
      filters: [{ name: "Subtitles", extensions: ["srt", "vtt", "ass"] }],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        video: { ...prev.video, subtitlePath: selected },
      }));
    }
  }, []);

  const handlePickReplaceAudio = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select audio track to attach/replace",
      filters: [
        { name: "Audio", extensions: ["mp3", "wav", "aac", "m4a", "flac", "ogg"] },
      ],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        video: { ...prev.video, replaceAudioPath: selected },
      }));
    }
  }, []);

  const handlePickReplaceBgImage = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select Green Screen replacement background photo",
      filters: [
        { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "avif", "bmp"] },
      ],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        image: {
          ...prev.image,
          replaceBgImage: selected,
          removeBgColor: prev.image.removeBgColor ?? "auto",
        },
      }));
      setActivePreset(null);
    }
  }, []);

  const handlePickImageLut = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select Adobe/DaVinci .cube 3D LUT file",
      filters: [{ name: "3D LUT (.cube)", extensions: ["cube"] }],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        image: { ...prev.image, lutPath: selected },
      }));
      setActivePreset(null);
    }
  }, []);

  const handlePickVideoLut = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: "Select .cube 3D LUT file for video grading",
      filters: [{ name: "3D LUT (.cube)", extensions: ["cube"] }],
    });
    if (typeof selected === "string") {
      setSettings((prev) => ({
        ...prev,
        video: { ...prev.video, lutPath: selected },
      }));
      setActivePreset(null);
    }
  }, []);

  const handleGenerateIconPack = useCallback(async (item: QueueItem) => {
    const dir = await open({
      multiple: false,
      directory: true,
      title: "Select folder for Favicon & App Icon Pack",
    });
    if (typeof dir !== "string") return;
    setBatchSummary("Generating Favicon & App Icon Pack...");
    try {
      const files = await invoke<string[]>("generate_icon_pack", {
        path: item.path,
        outputDir: dir,
      });
      setBatchSummary(`Generated ${files.length} icon pack files!`);
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setBatchSummary(`Icon pack failed: ${String(err)}`);
    }
  }, []);

  const handleApplyPreset = useCallback(async (preset: Preset) => {
    try {
      const presetSettings = await invoke<ConversionSettings>(
        "get_preset_settings",
        { preset }
      );
      setSettings((prev) => ({
        ...presetSettings,
        output: prev.output,
        maxCpuThreads: prev.maxCpuThreads,
        maxConcurrentVideos: prev.maxConcurrentVideos,
      }));
      setActivePreset(preset);
    } catch (err) {
      console.error("Failed to apply preset:", err);
    }
  }, []);

  const handleSettingsChange = useCallback((next: ConversionSettings) => {
    setSettings(next);
    setActivePreset(null);
  }, []);

  const handleSaveCustomPreset = useCallback(
    (name: string) => {
      const preset: CustomPreset = {
        id: `custom-${Date.now()}`,
        name,
        settings,
      };
      setCustomPresets((prev) => {
        const next = [...prev, preset];
        localStorage.setItem(CUSTOM_PRESETS_KEY, JSON.stringify(next));
        return next;
      });
      setActivePreset(preset.id);
    },
    [settings]
  );

  const handleApplyCustomPreset = useCallback((preset: CustomPreset) => {
    setSettings((prev) => ({
      ...preset.settings,
      output: prev.output,
      maxCpuThreads: prev.maxCpuThreads,
      maxConcurrentVideos: prev.maxConcurrentVideos,
    }));
    setActivePreset(preset.id);
  }, []);

  const handleDeleteCustomPreset = useCallback((id: string) => {
    setCustomPresets((prev) => {
      const next = prev.filter((p) => p.id !== id);
      localStorage.setItem(CUSTOM_PRESETS_KEY, JSON.stringify(next));
      return next;
    });
    setActivePreset((curr) => (curr === id ? null : curr));
  }, []);

  const handleExportPresets = useCallback(() => {
    const blob = new Blob([JSON.stringify(customPresets, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "wandel-presets.json";
    a.click();
    URL.revokeObjectURL(url);
  }, [customPresets]);

  const handleImportPresets = useCallback(() => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".json,application/json";
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return;
      try {
        const parsed = JSON.parse(await file.text()) as CustomPreset[];
        if (!Array.isArray(parsed)) return;
        setCustomPresets((prev) => {
          const merged = [...prev];
          const existingIds = new Set(prev.map((p) => p.id));
          for (const p of parsed) {
            if (p?.name && p?.settings && !existingIds.has(p.id)) {
              merged.push(p);
            }
          }
          localStorage.setItem(CUSTOM_PRESETS_KEY, JSON.stringify(merged));
          return merged;
        });
        setBatchSummary(`Imported ${parsed.length} preset(s)`);
      } catch (err) {
        console.error("Failed to import presets:", err);
      }
    };
    input.click();
  }, []);

  const handleWandel = useCallback(async () => {
    if (items.length === 0 || isConverting) return;

    setIsConverting(true);
    setBatchSummary(null);

    // Reset statuses for a fresh run
    setItems((prev) =>
      prev.map((item) => ({
        ...item,
        status: "pending",
        progress: 0,
        error: undefined,
      }))
    );

    const channel = new Channel<ProgressEvent>();
    const pendingProgress = new Map<string, number>();
    let rafId: number | null = null;
    const flushProgress = () => {
      rafId = null;
      if (pendingProgress.size === 0) return;
      const snapshot = new Map(pendingProgress);
      pendingProgress.clear();
      setItems((prev) =>
        prev.map((i) => {
          const pct = snapshot.get(i.id);
          return pct !== undefined ? { ...i, progress: pct } : i;
        })
      );
    };

    channel.onmessage = (msg) => {
      switch (msg.event) {
        case "fileStarted":
          setItems((prev) =>
            prev.map((i) =>
              i.id === msg.data.id
                ? {
                    ...i,
                    status: "converting",
                    progress: 5,
                    outputPath: msg.data.outputPath,
                  }
                : i
            )
          );
          break;
        case "fileProgress":
          pendingProgress.set(msg.data.id, msg.data.percent);
          if (rafId === null) {
            rafId = requestAnimationFrame(flushProgress);
          }
          break;
        case "fileCompleted": {
          pendingProgress.delete(msg.data.id);
          const matched = items.find((i) => i.id === msg.data.id);
          if (matched) {
            recordHistory({
              fileName: matched.fileName,
              outputPath: msg.data.outputPath,
              inputBytes: matched.sizeBytes,
              outputBytes: msg.data.outputBytes,
              source: "manual",
            });
          }
          setItems((prev) =>
            prev.map((i) =>
              i.id === msg.data.id
                ? {
                    ...i,
                    status: "completed",
                    progress: 100,
                    outputPath: msg.data.outputPath,
                    outputBytes: msg.data.outputBytes,
                    durationMs: msg.data.durationMs,
                  }
                : i
            )
          );
          break;
        }
        case "fileFailed":
          pendingProgress.delete(msg.data.id);
          setItems((prev) =>
            prev.map((i) =>
              i.id === msg.data.id
                ? { ...i, status: "failed", error: msg.data.error }
                : i
            )
          );
          break;
        case "fileCancelled":
          pendingProgress.delete(msg.data.id);
          setItems((prev) =>
            prev.map((i) =>
              i.id === msg.data.id ? { ...i, status: "cancelled" } : i
            )
          );
          break;
        case "batchFinished": {
          if (rafId !== null) {
            cancelAnimationFrame(rafId);
            rafId = null;
          }
          pendingProgress.clear();
          const secs = (msg.data.totalDurationMs / 1000).toFixed(2);
          const parts = [`${msg.data.completed} converted`];
          if (msg.data.failed > 0) parts.push(`${msg.data.failed} failed`);
          if (msg.data.cancelled > 0)
            parts.push(`${msg.data.cancelled} cancelled`);
          setBatchSummary(`${parts.join(" · ")} in ${secs}s`);
          break;
        }
      }
    };

    try {
      const jobs = items.map((item) => ({
        id: item.id,
        path: item.path,
        mediaKind: item.mediaKind,
        durationSecs: item.durationSecs,
        width: item.width,
        height: item.height,
        relativeDir: item.relativeDir,
        imageOverride: item.overrideImageFormat
          ? { ...settings.image, format: item.overrideImageFormat }
          : null,
        videoOverride: item.overrideVideoTarget
          ? { ...settings.video, target: item.overrideVideoTarget }
          : null,
      }));
      await invoke("start_wandel", {
        jobs,
        settings,
        onEvent: channel,
      });
    } catch (err) {
      console.error("Conversion error:", err);
    } finally {
      setIsConverting(false);
    }
  }, [items, isConverting, settings, recordHistory]);

  const handleCancel = useCallback(async () => {
    try {
      await invoke("cancel_wandel");
    } catch (err) {
      console.error("Cancel error:", err);
    }
  }, []);

  const handleMoveItem = useCallback((index: number, direction: -1 | 1) => {
    setItems((prev) => {
      const target = index + direction;
      if (target < 0 || target >= prev.length) return prev;
      const next = [...prev];
      const [moved] = next.splice(index, 1);
      next.splice(target, 0, moved);
      return next;
    });
  }, []);

  const handleMergePdf = useCallback(
    async (pageFit: PdfPageFit) => {
      const imagePaths = items
        .filter((i) => i.mediaKind === "image")
        .map((i) => i.path);
      if (imagePaths.length < 2) return;

      const dest = await save({
        title: "Save Merged PDF",
        defaultPath: "wandel_merged.pdf",
        filters: [{ name: "PDF Document", extensions: ["pdf"] }],
      });
      if (!dest) return;

      setBatchSummary("Merging images to PDF...");
      try {
        const bytes = await invoke<number>("merge_images_to_pdf", {
          paths: imagePaths,
          outputPath: dest,
          settings: settings.image,
          pageFit,
        });
        setBatchSummary(
          `Merged ${imagePaths.length} images into PDF (${(bytes / 1024).toFixed(0)} KB)`
        );
        await revealItemInDir(dest);
      } catch (err) {
        setBatchSummary(`PDF merge failed: ${String(err)}`);
      }
    },
    [items, settings.image]
  );

  const handleRetryFailed = useCallback(async () => {
    const failedItems = items.filter((i) => i.status === "failed");
    if (failedItems.length === 0 || isConverting) return;
    setIsConverting(true);
    setBatchSummary(null);

    const failedIds = new Set(failedItems.map((i) => i.id));
    setItems((prev) =>
      prev.map((item) =>
        failedIds.has(item.id)
          ? { ...item, status: "pending", progress: 0, error: undefined }
          : item
      )
    );

    const channel = new Channel<ProgressEvent>();
    channel.onmessage = (msg) => {
      if (msg.event === "fileStarted") {
        setItems((prev) =>
          prev.map((i) =>
            i.id === msg.data.id
              ? { ...i, status: "converting", progress: 5, outputPath: msg.data.outputPath }
              : i
          )
        );
      } else if (msg.event === "fileProgress") {
        setItems((prev) =>
          prev.map((i) =>
            i.id === msg.data.id ? { ...i, progress: msg.data.percent } : i
          )
        );
      } else if (msg.event === "fileCompleted") {
        setItems((prev) =>
          prev.map((i) =>
            i.id === msg.data.id
              ? {
                  ...i,
                  status: "completed",
                  progress: 100,
                  outputPath: msg.data.outputPath,
                  outputBytes: msg.data.outputBytes,
                  durationMs: msg.data.durationMs,
                }
              : i
          )
        );
      } else if (msg.event === "fileFailed") {
        setItems((prev) =>
          prev.map((i) =>
            i.id === msg.data.id
              ? { ...i, status: "failed", error: msg.data.error }
              : i
          )
        );
      } else if (msg.event === "batchFinished") {
        setBatchSummary(
          `Retry: ${msg.data.completed} converted · ${msg.data.failed} failed`
        );
      }
    };

    try {
      const jobs = failedItems.map((item) => ({
        id: item.id,
        path: item.path,
        mediaKind: item.mediaKind,
        durationSecs: item.durationSecs,
        width: item.width,
        height: item.height,
        relativeDir: item.relativeDir,
        imageOverride: item.overrideImageFormat
          ? { ...settings.image, format: item.overrideImageFormat }
          : null,
        videoOverride: item.overrideVideoTarget
          ? { ...settings.video, target: item.overrideVideoTarget }
          : null,
      }));
      await invoke("start_wandel", { jobs, settings, onEvent: channel });
    } finally {
      setIsConverting(false);
    }
  }, [items, isConverting, settings]);

  // Keyboard shortcuts: Cmd/Ctrl + K Command Palette, Cmd/Ctrl + Enter to Wandel, Esc to cancel, Cmd/Ctrl + V to paste images
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setShowCommandPalette((v) => !v);
      } else if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
        e.preventDefault();
        void handleWandel();
      } else if (
        e.key === "?" &&
        !(e.target instanceof HTMLInputElement) &&
        !(e.target instanceof HTMLTextAreaElement)
      ) {
        e.preventDefault();
        setShowShortcuts((v) => !v);
      } else if (e.key === "Escape" && isConverting) {
        void handleCancel();
      }
    };

    const onPaste = async (e: ClipboardEvent) => {
      if (isConverting || !e.clipboardData) return;
      const imageItems = Array.from(e.clipboardData.items).filter((item) =>
        item.type.startsWith("image/")
      );
      if (imageItems.length === 0) return;

      e.preventDefault();
      setIsInspecting(true);
      try {
        for (const clipItem of imageItems) {
          const file = clipItem.getAsFile();
          if (!file) continue;
          const buf = new Uint8Array(await file.arrayBuffer());
          const ext = clipItem.type.split("/")[1]?.replace("jpeg", "jpg") || "png";
          const inspected = await invoke<FileMetadata[]>("import_clipboard_image", {
            bytes: Array.from(buf),
            ext,
          });
          setItems((prev) => {
            const existing = new Set(prev.map((i) => i.id));
            const additions: QueueItem[] = inspected
              .filter((meta) => !existing.has(meta.id))
              .map((meta) => ({
                ...meta,
                status: "pending",
                progress: 0,
              }));
            return [...prev, ...additions];
          });
        }
      } catch (err) {
        console.error("Clipboard paste failed:", err);
      } finally {
        setIsInspecting(false);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("paste", onPaste);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("paste", onPaste);
    };
  }, [handleWandel, handleCancel, isConverting]);

  const imageCount = useMemo(
    () =>
      items.filter((i) => i.mediaKind === "image" || i.mediaKind === "pdf")
        .length,
    [items]
  );
  const pdfCount = useMemo(
    () => items.filter((i) => i.mediaKind === "pdf").length,
    [items]
  );
  const videoCount = useMemo(
    () =>
      items.filter((i) => i.mediaKind === "video" || i.mediaKind === "audio")
        .length,
    [items]
  );

  const overallProgress = useMemo(() => {
    if (items.length === 0) return 0;
    const sum = items.reduce((acc, i) => {
      if (i.status === "completed") return acc + 100;
      if (i.status === "converting") return acc + i.progress;
      return acc;
    }, 0);
    return sum / items.length;
  }, [items]);

  const handleRevealFile = useCallback(async (path: string) => {
    try {
      await revealItemInDir(path);
    } catch (err) {
      console.error("Reveal error:", err);
    }
  }, []);

  const toggleLocale = useCallback(() => {
    setLocale((prev) => {
      const next: Locale = prev === "en" ? "de" : "en";
      localStorage.setItem("wandel-locale", next);
      return next;
    });
  }, []);

  const paletteActions: PaletteAction[] = useMemo(
    () => [
      {
        id: "wandel",
        label: `Wandel (${items.length} file${items.length === 1 ? "" : "s"})`,
        shortcut: "⌘↵",
        run: () => void handleWandel(),
      },
      {
        id: "add-files",
        label: t(locale, "addFiles"),
        run: () => void handleAddFiles(),
      },
      {
        id: "add-folder",
        label: t(locale, "addFolder"),
        run: () => void handleAddFolder(),
      },
      {
        id: "preset-web",
        label: "Apply Preset: Web Optimized",
        run: () => void handleApplyPreset("web_optimized"),
      },
      {
        id: "preset-hq",
        label: "Apply Preset: High Quality",
        run: () => void handleApplyPreset("high_quality"),
      },
      {
        id: "preset-small",
        label: "Apply Preset: Small Size",
        run: () => void handleApplyPreset("small_size"),
      },
      ...customPresets.map((cp) => ({
        id: `custom-preset-${cp.id}`,
        label: `Apply Custom Preset: ${cp.name}`,
        run: () => handleApplyCustomPreset(cp),
      })),
      {
        id: "audio-tags",
        label: "Open Audio Tag Editor Studio (Single & Bulk)",
        run: () => {
          const audioPaths = items
            .filter((i) => i.mediaKind === "audio")
            .map((i) => i.path);
          setAudioTagModal({ paths: audioPaths, initialSelectedPath: null });
        },
      },
      {
        id: "image-meta",
        label: "Open Photo Metadata & AI Provenance Editor (Single & Bulk)",
        run: () => {
          const imgPaths = items
            .filter((i) => i.mediaKind === "image")
            .map((i) => i.path);
          setImageMetaModal({ paths: imgPaths, initialSelectedPath: null });
        },
      },
      {
        id: "video-meta",
        label: "Open Video Metadata & Chapters Studio (Single & Bulk)",
        run: () => {
          const vidPaths = items
            .filter((i) => i.mediaKind === "video")
            .map((i) => i.path);
          setVideoMetaModal({ paths: vidPaths, initialSelectedPath: null });
        },
      },
      {
        id: "video-editor",
        label: "Open Video Editor Studio (Multi-Track Timeline & 46 Transitions)",
        run: () => {
          const mediaPaths = items
            .filter((i) => i.mediaKind === "video" || i.mediaKind === "image")
            .map((i) => i.path);
          setVideoEditorPaths(mediaPaths);
        },
      },
      {
        id: "auto-transcript",
        label: "Auto Transcript: Video or Audio to Subtitles & Text",
        run: () => setSubtitleEditorOpen("auto"),
      },
      {
        id: "manual-transcript",
        label: "Manual Transcript: Play Media & Type Timed Lines",
        run: () => setSubtitleEditorOpen("manual"),
      },
      {
        id: "tts-studio",
        label: "Open Offline Voiceover (TTS) & AI Model Manager (TTS + LLMs)",
        run: () => {
          const firstPdf = items.find((i) => i.mediaKind === "pdf")?.path;
          setTtsModalState({ initialPdfPath: firstPdf });
        },
      },
      {
        id: "qr",
        label: "Open QR Code Generator",
        run: () => setShowQrModal(true),
      },
      {
        id: "mcp",
        label: "Open MCP Server Integration (AI Agents)",
        run: () => setShowMcpModal(true),
      },
      {
        id: "pipeline",
        label: "Open Composable Pipeline Runner",
        run: () => setShowPipelineModal(true),
      },
      {
        id: "shortcuts",
        label: "Show Keyboard Shortcuts & About",
        shortcut: "?",
        run: () => setShowShortcuts(true),
      },
      {
        id: "watch",
        label: "Open Watch Folders (Auto-Wandel)",
        run: () => setShowWatchModal(true),
      },
      {
        id: "history",
        label: "Open Conversion History",
        run: () => setShowHistory(true),
      },
      {
        id: "theme",
        label: darkMode ? "Switch to Light Mode" : "Switch to Dark Mode",
        run: () => setDarkMode((v) => !v),
      },
      {
        id: "lang",
        label: `Switch Language (${locale === "en" ? "Deutsch" : "English"})`,
        run: toggleLocale,
      },
    ],
    [
      items.length,
      locale,
      darkMode,
      handleWandel,
      handleAddFiles,
      handleAddFolder,
      handleApplyPreset,
      customPresets,
      handleApplyCustomPreset,
      toggleLocale,
    ]
  );

  return (
    <div className="relative flex h-full flex-col bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
      {/* Top Header */}
      <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-zinc-200 bg-white/80 px-4 backdrop-blur-md dark:border-zinc-800/80 dark:bg-zinc-950/80">
        <div className="flex items-center gap-2.5 shrink-0 whitespace-nowrap">
          <WandelIcon className="h-8 w-8 shrink-0 drop-shadow-sm" />
          <div className="leading-tight">
            <h1 className="text-sm font-bold tracking-tight whitespace-nowrap">Wandel</h1>
            <p className="text-[11px] text-zinc-500 dark:text-zinc-400 whitespace-nowrap">
              {t(locale, "subtitle")}
            </p>
          </div>
        </div>

        <div className="flex min-w-0 flex-1 items-center justify-end gap-1.5 overflow-x-auto">
          {hardware && (
            <div className="hidden 2xl:flex items-center gap-2 shrink-0 whitespace-nowrap rounded-full border border-zinc-200 bg-zinc-100/80 px-3 py-1 text-[11px] font-medium text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400">
              <span className="flex items-center gap-1">
                <Cpu className="h-3 w-3 text-indigo-500" />
                {hardware.cpuCores} cores
              </span>
              {hardware.gpuBackendName && (
                <>
                  <span className="text-zinc-300 dark:text-zinc-700">·</span>
                  <span className="flex items-center gap-1">
                    <Zap className="h-3 w-3 text-amber-500" />
                    {hardware.gpuBackendName}
                  </span>
                </>
              )}
            </div>
          )}

          <button
            type="button"
            onClick={() => setShowCommandPalette(true)}
            className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2 py-1.5 text-[11px] font-semibold text-zinc-500 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-900 cursor-pointer"
            title="Command Palette (⌘K)"
          >
            <Command className="h-3 w-3 shrink-0" />
            <span>K</span>
          </button>

          <button
            type="button"
            onClick={() => setShowWatchModal(true)}
            className="relative inline-flex items-center gap-1.5 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2 py-1.5 text-xs font-medium text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
            title="Watch Folders (Auto-Wandel)"
          >
            <Radio
              className={`h-3.5 w-3.5 shrink-0 ${
                watchFolders.length > 0 ? "text-emerald-500" : "text-zinc-400"
              }`}
            />
            <span className="hidden xl:inline">{t(locale, "watch")}</span>
            {watchFolders.length > 0 && (
              <span className="h-2 w-2 rounded-full bg-emerald-500 animate-pulse" />
            )}
          </button>

          <button
            type="button"
            onClick={() => setShowHistory(true)}
            className="inline-flex items-center gap-1.5 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2 py-1.5 text-xs font-medium text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
            title="Conversion History & Stats"
          >
            <History className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
            <span className="hidden xl:inline">{t(locale, "history")}</span>
          </button>

          <button
            type="button"
            onClick={() => setShowMcpModal(true)}
            className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2 py-1.5 text-[11px] font-semibold text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
            title="MCP Server Integration (Headless & UI)"
          >
            <Plug className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
            <span className="hidden xl:inline">MCP</span>
          </button>

          <button
            type="button"
            onClick={() => {
              const audioPaths = items
                .filter((i) => i.mediaKind === "audio")
                .map((i) => i.path);
              setAudioTagModal({ paths: audioPaths, initialSelectedPath: null });
            }}
            className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2 py-1.5 text-[11px] font-semibold text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
            title="Audio Tag Editor Studio (Single & Bulk ID3/FLAC/M4A)"
          >
            <Tag className="h-3.5 w-3.5 shrink-0 text-violet-500" />
            <span className="hidden xl:inline">Tags</span>
          </button>

          <button
            type="button"
            onClick={() => {
              const mediaPaths = items
                .filter((i) => i.mediaKind === "video" || i.mediaKind === "image")
                .map((i) => i.path);
              setVideoEditorPaths(mediaPaths);
            }}
            className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-2.5 py-1.5 text-[11px] font-semibold text-indigo-600 transition hover:bg-indigo-500/20 dark:border-indigo-500/40 dark:text-indigo-300 cursor-pointer"
            title="Video Editor Studio (Timeline, Top 10 + 46 Transitions, Crop, Extract Audio)"
          >
            <Clapperboard className="h-3.5 w-3.5 text-indigo-500" />
            <span className="hidden md:inline">Editor</span>
          </button>

          <button
            type="button"
            onClick={() => {
              const firstPdf = items.find((i) => i.mediaKind === "pdf")?.path;
              setTtsModalState({ initialPdfPath: firstPdf });
            }}
            className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2.5 py-1.5 text-[11px] font-semibold text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
            title="Offline Voiceover (TTS), PDF-to-Audiobook & On-Demand AI Models (TTS + LLMs)"
          >
            <Mic className="h-3.5 w-3.5 text-emerald-500" />
            <span className="hidden md:inline">TTS / AI</span>
          </button>

          <button
            type="button"
            onClick={() => {
              const imgPaths = items
                .filter((i) => i.mediaKind === "image")
                .map((i) => i.path);
              setImageMetaModal({ paths: imgPaths, initialSelectedPath: null });
            }}
            className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-200 px-2 py-1.5 text-[11px] font-semibold text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900 cursor-pointer"
            title="Photo Metadata & AI Provenance Editor (Single & Bulk XMP/EXIF/IPTC)"
          >
            <Camera className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
            <span className="hidden xl:inline">Photo Meta</span>
          </button>

          <button
            type="button"
            onClick={() => setShowQrModal(true)}
            className="rounded-lg border border-zinc-200 p-1.5 text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-800 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-900 cursor-pointer"
            title="QR Code Generator"
          >
            <QrCode className="h-4 w-4" />
          </button>

          <button
            type="button"
            onClick={() => setShowShortcuts(true)}
            className="rounded-lg border border-zinc-200 p-1.5 text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-800 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-900 cursor-pointer"
            title="Keyboard Shortcuts & About (?)"
          >
            <HelpCircle className="h-4 w-4" />
          </button>

          <button
            type="button"
            onClick={toggleLocale}
            className="rounded-lg border border-zinc-200 px-2 py-1.5 text-[11px] font-bold uppercase text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-900 cursor-pointer"
            title="Switch Language (EN / DE)"
          >
            {locale}
          </button>

          <button
            type="button"
            onClick={() => setDarkMode((v) => !v)}
            className="rounded-lg border border-zinc-200 p-2 text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-900 cursor-pointer"
            title="Toggle light/dark theme"
          >
            {darkMode ? (
              <Sun className="h-4 w-4" />
            ) : (
              <Moon className="h-4 w-4" />
            )}
          </button>
        </div>
      </header>

      {/* Mobile / Narrow Viewport Tab Switcher */}
      <div className="flex border-b border-zinc-200 bg-white/90 px-4 py-1.5 md:hidden dark:border-zinc-800 dark:bg-zinc-950/90">
        <div className="grid w-full grid-cols-2 gap-1 rounded-lg bg-zinc-100 p-0.5 text-xs font-semibold dark:bg-zinc-900">
          <button
            type="button"
            onClick={() => setMobileTab("queue")}
            className={`rounded-md py-1.5 transition cursor-pointer ${
              mobileTab === "queue"
                ? "bg-white text-indigo-600 shadow-xs dark:bg-zinc-800 dark:text-indigo-400"
                : "text-zinc-500"
            }`}
          >
            Queue ({items.length})
          </button>
          <button
            type="button"
            onClick={() => setMobileTab("settings")}
            className={`rounded-md py-1.5 transition cursor-pointer ${
              mobileTab === "settings"
                ? "bg-white text-indigo-600 shadow-xs dark:bg-zinc-800 dark:text-indigo-400"
                : "text-zinc-500"
            }`}
          >
            Settings &amp; Wandel
          </button>
        </div>
      </div>

      {/* Main Content Split */}
      <main className="flex min-h-0 flex-1 overflow-hidden">
        {/* Left: Drop Zone / File Queue */}
        <section
          className={`${
            mobileTab === "queue" ? "flex" : "hidden"
          } min-h-0 min-w-0 flex-1 flex-col overflow-hidden p-4 md:flex md:p-5`}
        >
          {items.length === 0 ? (
            <DropZone
              isDragging={isDragging}
              isInspecting={isInspecting}
              onAddFiles={handleAddFiles}
              onAddFolder={handleAddFolder}
            />
          ) : (
            <FileQueue
              items={items}
              settings={settings}
              isConverting={isConverting}
              onRemoveItem={(id) =>
                setItems((prev) => prev.filter((i) => i.id !== id))
              }
              onClearAll={() => {
                setItems([]);
                setBatchSummary(null);
              }}
              onClearCompleted={() =>
                setItems((prev) => prev.filter((i) => i.status !== "completed"))
              }
              onAddFiles={handleAddFiles}
              onAddFolder={handleAddFolder}
              onRevealFile={handleRevealFile}
              onPreviewItem={setPreviewItem}
              onInspectItem={setInspectItem}
              onGenerateIconPack={handleGenerateIconPack}
              onGenerateSocialKit={handleGenerateSocialKit}
              onExtractGifFrames={handleExtractGifFrames}
              onOverrideImageFormat={(id: string, format: ImageFormat | undefined) =>
                setItems((prev) =>
                  prev.map((i) =>
                    i.id === id ? { ...i, overrideImageFormat: format } : i
                  )
                )
              }
              onOverrideVideoTarget={(id: string, target: VideoTarget | undefined) =>
                setItems((prev) =>
                  prev.map((i) =>
                    i.id === id ? { ...i, overrideVideoTarget: target } : i
                  )
                )
              }
              onMoveItem={handleMoveItem}
              onRetryFailed={handleRetryFailed}
              onMergePdf={handleMergePdf}
              onCreateGrid={handleCreateGrid}
              onCompareImages={handleCompareImages}
              onPixelDiff={handlePixelDiff}
              onCreateSlideshow={handleCreateSlideshow}
              onCreateAnimatedGif={handleCreateAnimatedGif}
              onStitchImages={handleStitchImages}
              onCreateSpriteSheet={handleCreateSpriteSheet}
              onMergeVideos={handleMergeVideos}
              onCompareVideos={handleCompareVideos}
              onPipVideos={handlePipVideos}
              onVideoGrid={handleVideoGrid}
              onCrossfadeVideos={handleCrossfadeVideos}
              onCreateTitleCard={handleCreateTitleCard}
              onComparePdfs={handleComparePdfs}
              onMergePdfs={handleMergePdfs}
              onInterleavePdfs={handleInterleavePdfs}
              onSplitPdf={handleSplitPdf}
              onCompressPdf={handleCompressPdf}
              onRotatePdf={handleRotatePdf}
              onReorderPdf={handleReorderPdf}
              onReversePdf={handleReversePdf}
              onOrganizePdf={setPdfOrganizerItem}
              onStampPdf={handleStampPdf}
              onNumberPdf={handleNumberPdf}
              onExtractPdfImages={handleExtractPdfImages}
              onExtractPdfText={handleExtractPdfText}
              onExportPdfMarkdown={handleExportPdfMarkdown}
              onTwoUpPdf={handleTwoUpPdf}
              onBookletPdf={handleBookletPdf}
              onNormalizePdf={handleNormalizePdf}
              onPosterTilePdf={handlePosterTilePdf}
              onHeaderFooterPdf={handleHeaderFooterPdf}
              onGrayscalePdf={handleGrayscalePdf}
              onBatesPdf={handleBatesPdf}
              onStampPdfLogo={handleStampPdfLogo}
              onAddPdfMargins={handleAddPdfMargins}
              onStampPdfQr={handleStampPdfQr}
              onStripPdfAnnots={handleStripPdfAnnots}
              onCropPdfBox={handleCropPdfBox}
              onSplitPdfOddEven={handleSplitPdfOddEven}
              onDuplicatePdfPages={handleDuplicatePdfPages}
              onSplitPdfChunks={handleSplitPdfChunks}
              onFourUpPdf={handleFourUpPdf}
              onInsertBlankPdfPages={handleInsertBlankPdfPages}
              onAddPdfCover={handleAddPdfCover}
              onPdfLongImage={handlePdfLongImage}
              onScanPdfQr={handleScanPdfQr}
              onRedactPdf={handleRedactPdf}
              onExtractPdfLinks={handleExtractPdfLinks}
              onExtractPdfBookmarks={handleExtractPdfBookmarks}
              onSetPdfBookmarks={handleSetPdfBookmarks}
              onEditPdfMeta={handleEditPdfMeta}
              onDeblankPdf={handleDeblankPdf}
              onCropPdfMargins={handleCropPdfMargins}
              onDarkModePdf={handleDarkModePdf}
              onScrubPdf={handleScrubPdf}
              onPaletteItem={setPaletteItem}
              onDataUrlItem={setDataUrlItem}
              onResponsiveSetItem={handleGenerateResponsiveSet}
              onSliceImage={handleSliceImage}
              onStoryboardItem={handleCreateStoryboard}
              onExtractFrames={handleExtractFrames}
              onExtractPoster={handleExtractPoster}
              onAudioWaveform={handleAudioWaveform}
              onPodcastVideo={handlePodcastVideo}
              onSplitMedia={handleSplitMedia}
              onExportCsv={handleExportCsv}
              onRequeueOutputs={handleRequeueOutputs}
              onMergeAudio={handleMergeAudio}
              onBulkAudioTags={() => {
                const audioPaths = items
                  .filter((i) => i.mediaKind === "audio")
                  .map((i) => i.path);
                if (audioPaths.length > 0) {
                  setAudioTagModal({ paths: audioPaths, initialSelectedPath: null });
                }
              }}
              onEditAudioTags={(item) => {
                const audioPaths = items
                  .filter((i) => i.mediaKind === "audio")
                  .map((i) => i.path);
                setAudioTagModal({
                  paths: audioPaths.length > 0 ? audioPaths : [item.path],
                  initialSelectedPath: item.path,
                });
              }}
              onBulkImageMeta={() => {
                const imgPaths = items
                  .filter((i) => i.mediaKind === "image")
                  .map((i) => i.path);
                setImageMetaModal({ paths: imgPaths, initialSelectedPath: null });
              }}
              onEditImageMeta={(item) => {
                const imgPaths = items
                  .filter((i) => i.mediaKind === "image")
                  .map((i) => i.path);
                setImageMetaModal({
                  paths: imgPaths.length > 0 ? imgPaths : [item.path],
                  initialSelectedPath: item.path,
                });
              }}
              onBulkVideoMeta={() => {
                const vidPaths = items
                  .filter((i) => i.mediaKind === "video")
                  .map((i) => i.path);
                setVideoMetaModal({ paths: vidPaths, initialSelectedPath: null });
              }}
              onEditVideoMeta={(item) => {
                const vidPaths = items
                  .filter((i) => i.mediaKind === "video")
                  .map((i) => i.path);
                setVideoMetaModal({
                  paths: vidPaths.length > 0 ? vidPaths : [item.path],
                  initialSelectedPath: item.path,
                });
              }}
              onOpenVideoEditor={() => {
                const mediaPaths = items
                  .filter((i) => i.mediaKind === "video" || i.mediaKind === "image")
                  .map((i) => i.path);
                setVideoEditorPaths(mediaPaths);
              }}
              onFindDuplicates={handleFindDuplicates}
              onOpenPipeline={() => setShowPipelineModal(true)}
            />
          )}
        </section>

        {/* Right: Settings & Wandel CTA */}
        <aside
          className={`${
            mobileTab === "settings" ? "flex w-full" : "hidden"
          } min-h-0 h-full shrink-0 flex-col overflow-hidden border-l border-zinc-200 bg-white/70 p-4 md:flex md:w-[340px] dark:border-zinc-800/80 dark:bg-zinc-900/40`}
        >
          <SettingsPanel
            settings={settings}
            activePreset={activePreset}
            customPresets={customPresets}
            hardware={hardware}
            imageCount={imageCount}
            pdfCount={pdfCount}
            videoCount={videoCount}
            previewImagePath={
              (previewItem?.mediaKind === "image" ? previewItem.path : null) ??
              items.find((i) => i.mediaKind === "image")?.path ??
              null
            }
            disabled={isConverting}
            minimizeToTray={minimizeToTray}
            onToggleMinimizeToTray={setMinimizeToTray}
            onChange={handleSettingsChange}
            onApplyPreset={handleApplyPreset}
            onApplyCustomPreset={handleApplyCustomPreset}
            onSaveCustomPreset={handleSaveCustomPreset}
            onDeleteCustomPreset={handleDeleteCustomPreset}
            onExportPresets={handleExportPresets}
            onImportPresets={handleImportPresets}
            onResetSettings={handleResetSettings}
            onPickOutputDir={handlePickOutputDir}
            onPickWatermark={handlePickWatermark}
            onPickReplaceBgImage={handlePickReplaceBgImage}
            onPickImageLut={handlePickImageLut}
            onPickVideoLut={handlePickVideoLut}
            onPickVideoWatermark={handlePickVideoWatermark}
            onPickSubtitle={handlePickSubtitle}
            onEditSubtitles={() => setSubtitleEditorOpen("edit")}
            onAutoTranscript={() => setSubtitleEditorOpen("auto")}
            onPickReplaceAudio={handlePickReplaceAudio}
            onOpenVisualCrop={(kind) => {
              const target = items.find((i) => i.mediaKind === kind);
              if (target) {
                setPreviewInitialCrop(true);
                setPreviewItem(target);
              }
            }}
          />
          <div className="shrink-0">
            <WandelButton
              totalFiles={items.length}
              isConverting={isConverting}
              overallProgress={overallProgress}
              onWandel={handleWandel}
              onCancel={handleCancel}
            />
          </div>
        </aside>
      </main>

      <Suspense fallback={null}>
      {previewItem && previewItem.mediaKind === "image" && (
        <PreviewModal
          item={previewItem}
          settings={
            previewItem.overrideImageFormat
              ? { ...settings.image, format: previewItem.overrideImageFormat }
              : settings.image
          }
          initialMode={previewInitialCrop ? "crop" : "compare"}
          onApplyCustomCrop={(customCrop) =>
            setSettings((prev) => ({
              ...prev,
              image: { ...prev.image, customCrop },
            }))
          }
          onApplyBlurRegions={(blurRegions) =>
            setSettings((prev) => ({
              ...prev,
              image: { ...prev.image, blurRegions },
            }))
          }
          onApplyWatermarkPlacement={({ customX, customY, sizePercent }) =>
            setSettings((prev) => ({
              ...prev,
              image: {
                ...prev.image,
                ...(prev.image.watermark
                  ? {
                      watermark: {
                        ...prev.image.watermark,
                        position: "custom",
                        customX,
                        customY,
                        scalePercent: sizePercent,
                      },
                    }
                  : prev.image.textWatermark
                  ? {
                      textWatermark: {
                        ...prev.image.textWatermark,
                        position: "custom",
                        customX,
                        customY,
                        fontSizePercent: sizePercent,
                      },
                    }
                  : {}),
              },
            }))
          }
          onClose={() => {
            setPreviewInitialCrop(false);
            setPreviewItem(null);
          }}
        />
      )}

      {previewItem && previewItem.mediaKind === "audio" && (
        <AudioPreviewModal
          item={previewItem}
          trimStartSecs={settings.video.trimStartSecs}
          trimEndSecs={settings.video.trimEndSecs}
          audioSettings={settings.video}
          onUpdateAudioSettings={(patch) =>
            setSettings((prev) => ({
              ...prev,
              video: { ...prev.video, ...patch },
            }))
          }
          onApplyTrim={(start, end) =>
            setSettings((prev) => ({
              ...prev,
              video: {
                ...prev.video,
                trimStartSecs: start,
                trimEndSecs: end,
              },
            }))
          }
          onClose={() => {
            setPreviewInitialCrop(false);
            setPreviewItem(null);
          }}
        />
      )}

      {subtitleEditorOpen && (
        <SubtitleEditorModal
          subtitlePath={subtitleEditorOpen === "edit" ? settings.video.subtitlePath : null}
          mediaPath={items.find((i) => i.mediaKind === "video" || i.mediaKind === "audio")?.path}
          startWithTranscript={subtitleEditorOpen === "edit" ? null : subtitleEditorOpen}
          offsetSecs={settings.video.subtitleOffsetSecs ?? 0}
          onSaved={(savedPath, cueCount) => {
            setSettings((prev) => ({
              ...prev,
              video: {
                ...prev.video,
                subtitlePath: savedPath,
                subtitleOffsetSecs: 0,
              },
            }));
            setBatchSummary(`Saved ${cueCount} subtitle cue(s) to ${savedPath.split(/[\\/]/).pop()}`);
          }}
          onClose={() => setSubtitleEditorOpen(null)}
        />
      )}
      {previewItem && previewItem.mediaKind === "video" && (
        <VideoPreviewModal
          item={previewItem}
          trimStartSecs={settings.video.trimStartSecs}
          trimEndSecs={settings.video.trimEndSecs}
          initialCropMode={previewInitialCrop}
          videoCrop={settings.video.customCrop}
          videoWatermark={settings.video.watermark}
          videoTextWatermark={settings.video.textWatermark}
          videoCaption={settings.video.captionText}
          subtitlePath={settings.video.subtitlePath}
          subtitlePosition={settings.video.subtitlePosition}
          subtitleStyle={settings.video.subtitleStyle}
          subtitleSizePercent={settings.video.subtitleSizePercent}
          subtitleOffsetSecs={settings.video.subtitleOffsetSecs}
          subtitleKaraoke={settings.video.subtitleKaraoke}
          subtitleAccentHex={settings.video.subtitleAccentHex}
          progressBarHex={settings.video.progressBarHex}
          watermarkStartSecs={settings.video.watermarkStartSecs}
          watermarkEndSecs={settings.video.watermarkEndSecs}
          videoSettings={settings.video}
          onUpdateVideoSettings={(patch) =>
            setSettings((prev) => ({
              ...prev,
              video: { ...prev.video, ...patch },
            }))
          }
          onApplyVideoCrop={(customCrop) =>
            setSettings((prev) => ({
              ...prev,
              video: { ...prev.video, customCrop },
            }))
          }
          onUpdateWatermarkPos={(kind, x, y) =>
            setSettings((prev) => ({
              ...prev,
              video:
                kind === "logo" && prev.video.watermark
                  ? {
                      ...prev.video,
                      watermark: {
                        ...prev.video.watermark,
                        position: "custom",
                        customX: x,
                        customY: y,
                      },
                    }
                  : kind === "text" && prev.video.textWatermark
                  ? {
                      ...prev.video,
                      textWatermark: {
                        ...prev.video.textWatermark,
                        position: "custom",
                        customX: x,
                        customY: y,
                      },
                    }
                  : prev.video,
            }))
          }
          onApplyTrim={(start, end) =>
            setSettings((prev) => ({
              ...prev,
              video: {
                ...prev.video,
                trimStartSecs: start,
                trimEndSecs: end,
              },
            }))
          }
          onClose={() => {
            setPreviewInitialCrop(false);
            setPreviewItem(null);
          }}
        />
      )}

      {showHistory && (
        <HistoryDrawer
          entries={history}
          stats={lifetimeStats}
          onClose={() => setShowHistory(false)}
          onClear={() => {
            setHistory([]);
            localStorage.removeItem(HISTORY_KEY);
          }}
          onRevealFile={handleRevealFile}
        />
      )}

      {showWatchModal && (
        <WatchFolderModal
          folders={watchFolders}
          onAddFolder={handleAddWatchFolder}
          onStopFolder={handleStopWatchFolder}
          onClose={() => setShowWatchModal(false)}
        />
      )}

      {inspectItem && (
        <MetadataModal
          item={inspectItem}
          onClose={() => setInspectItem(null)}
        />
      )}

      {audioTagModal && (
        <AudioTagEditorModal
          paths={audioTagModal.paths}
          initialSelectedPath={audioTagModal.initialSelectedPath}
          onClose={() => setAudioTagModal(null)}
          onStatus={(msg) => setBatchSummary(msg)}
          onFilesRenamed={(pairs) => {
            const renameMap = new Map(pairs);
            setItems((prev) =>
              prev.map((it) => {
                const nextPath = renameMap.get(it.path);
                if (!nextPath) return it;
                const nextName = nextPath.split(/[\\/]/).pop() ?? it.fileName;
                return { ...it, path: nextPath, fileName: nextName };
              })
            );
          }}
        />
      )}

      {imageMetaModal && (
        <ImageMetaEditorModal
          paths={imageMetaModal.paths}
          initialSelectedPath={imageMetaModal.initialSelectedPath}
          onClose={() => setImageMetaModal(null)}
          onStatus={(msg) => setBatchSummary(msg)}
          onFilesRenamed={(pairs) => {
            const renameMap = new Map(pairs);
            setItems((prev) =>
              prev.map((it) => {
                const nextPath = renameMap.get(it.path);
                if (!nextPath) return it;
                const nextName = nextPath.split(/[\\/]/).pop() ?? it.fileName;
                return { ...it, path: nextPath, fileName: nextName };
              })
            );
          }}
        />
      )}

      {videoMetaModal && (
        <VideoMetaEditorModal
          paths={videoMetaModal.paths}
          initialSelectedPath={videoMetaModal.initialSelectedPath}
          onClose={() => setVideoMetaModal(null)}
          onStatus={(msg) => setBatchSummary(msg)}
        />
      )}

      {videoEditorPaths && (
        <VideoEditorModal
          initialVideoPaths={videoEditorPaths}
          onClose={() => setVideoEditorPaths(null)}
          onStatus={(msg) => setBatchSummary(msg)}
        />
      )}

      {ttsModalState && (
        <TtsStudioModal
          initialPdfPath={ttsModalState.initialPdfPath}
          onClose={() => setTtsModalState(null)}
          onStatus={(msg) => setBatchSummary(msg)}
        />
      )}

      {showCommandPalette && (
        <CommandPalette
          locale={locale}
          actions={paletteActions}
          onClose={() => setShowCommandPalette(false)}
        />
      )}

      {showMcpModal && <McpModal onClose={() => setShowMcpModal(false)} />}

      {showPipelineModal && (
        <PipelineModal
          items={items}
          onClose={() => setShowPipelineModal(false)}
          onCompleted={(summary) => setBatchSummary(summary)}
        />
      )}

      {/* Floating Dismissible Toast Notification */}
      {batchSummary && (
        <div
          role="status"
          className="fixed bottom-4 left-4 z-40 flex max-w-md items-center gap-2.5 rounded-xl border border-emerald-500/30 bg-white/95 px-3.5 py-2.5 text-xs font-medium text-zinc-800 shadow-lg backdrop-blur-md dark:bg-zinc-900/95 dark:text-zinc-100"
        >
          <span className="h-2 w-2 shrink-0 rounded-full bg-emerald-500" />
          <span className="truncate">{batchSummary}</span>
          <button
            type="button"
            onClick={() => setBatchSummary(null)}
            className="ml-1 rounded p-0.5 text-zinc-400 transition hover:bg-zinc-200/70 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200 cursor-pointer"
            aria-label="Dismiss notification"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {paletteItem && (
        <PaletteModal
          item={paletteItem}
          onClose={() => setPaletteItem(null)}
        />
      )}

      {pdfOrganizerItem && (
        <PdfOrganizerModal
          item={pdfOrganizerItem}
          onClose={() => setPdfOrganizerItem(null)}
          onSaved={(summary) => setBatchSummary(summary)}
        />
      )}

      {dataUrlItem && (
        <DataUrlModal
          item={dataUrlItem}
          settings={
            dataUrlItem.overrideImageFormat
              ? { ...settings.image, format: dataUrlItem.overrideImageFormat }
              : settings.image
          }
          onClose={() => setDataUrlItem(null)}
        />
      )}

      {showQrModal && <QrModal onClose={() => setShowQrModal(false)} />}

      {showShortcuts && (
        <ShortcutsModal
          hardware={hardware}
          onClose={() => setShowShortcuts(false)}
        />
      )}
      </Suspense>

      {/* Full-Window Drag Overlay when Queue already has files */}
      {isDragging && items.length > 0 && (
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-indigo-950/50 backdrop-blur-sm">
          <div className="flex flex-col items-center rounded-2xl border-2 border-dashed border-indigo-400 bg-zinc-900/90 px-10 py-8 text-white shadow-2xl">
            <UploadCloud className="mb-3 h-10 w-10 text-indigo-400" />
            <p className="text-base font-semibold">Drop files to add to Wandel</p>
          </div>
        </div>
      )}
    </div>
  );
}
