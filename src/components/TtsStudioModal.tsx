import { useCallback, useEffect, useMemo, useState } from "react";
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  AudioLines,
  Brain,
  CheckCircle2,
  Download,
  FileText,
  HardDrive,
  Loader2,
  Mic,
  PauseCircle,
  Play,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  Volume2,
  X,
} from "lucide-react";
import {
  AiModelCategory,
  AiModelStatus,
  DEFAULT_BRANDING,
  formatBytes,
  ModelDownloadProgress,
  TtsAudioFormat,
  TtsEngineKind,
  TtsOptions,
  TtsResult,
  TtsVoiceInfo,
} from "../types";

interface TtsStudioModalProps {
  onClose: () => void;
  onStatus?: (msg: string) => void;
  /** Optional initial PDF path to load text from (PDF -> Audiobook flow). */
  initialPdfPath?: string;
  /** When opened from VideoEditorModal, adds synthesized voiceover directly to Audio Line + optional Track T1 captions. */
  onInsertToTimeline?: (result: TtsResult, scriptText: string, addCaptions: boolean) => void;
}

function formatEta(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs) || secs <= 0) return "";
  if (secs < 60) return `ETA ${Math.ceil(secs)}s`;
  const mins = Math.floor(secs / 60);
  const rem = Math.ceil(secs % 60);
  return `ETA ${mins}m ${rem}s`;
}

const DEFAULT_MODELS_BASE_URL = "https://wandel.meghrazchi.com";
const MODELS_BASE_URL_KEY = "wandel_ai_models_base_url_v1";

function loadSavedModelsBaseUrl(): string {
  try {
    const raw = localStorage.getItem(MODELS_BASE_URL_KEY);
    if (raw && raw.trim()) return raw.trim();
  } catch {
    // ignore
  }
  return DEFAULT_MODELS_BASE_URL;
}

export function TtsStudioModal({
  onClose,
  onStatus,
  initialPdfPath,
  onInsertToTimeline,
}: TtsStudioModalProps) {
  const [activeTab, setActiveTab] = useState<"studio" | "models">("studio");
  const [modelFilter, setModelFilter] = useState<"all" | AiModelCategory>("all");

  // Voices & Models state
  const [modelsBaseUrl, setModelsBaseUrl] = useState<string>(() => loadSavedModelsBaseUrl());
  const [modelsBaseUrlDraft, setModelsBaseUrlDraft] = useState<string>(() =>
    loadSavedModelsBaseUrl()
  );
  const [voices, setVoices] = useState<TtsVoiceInfo[]>([]);
  const [models, setModels] = useState<AiModelStatus[]>([]);
  const [refreshingCatalog, setRefreshingCatalog] = useState(false);

  // Active download telemetry (for TTS or LLM on-demand downloads)
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<ModelDownloadProgress | null>(null);

  // Studio synthesis state
  const [text, setText] = useState(
    "Welcome to Wandel Studio. Everything runs privately and offline on your device."
  );
  const [engine, setEngine] = useState<TtsEngineKind>("auto");
  const [voiceId, setVoiceId] = useState<string>("");
  const [speed, setSpeed] = useState(1.0);
  const [pitchSemitones, setPitchSemitones] = useState(0);
  const [format, setFormat] = useState<TtsAudioFormat>(onInsertToTimeline ? "wav" : "mp3");
  const [normalizeLufs, setNormalizeLufs] = useState(true);
  const [generateSrt, setGenerateSrt] = useState(false);
  const [addCaptionsToTimeline, setAddCaptionsToTimeline] = useState(true);
  const [embedBranding, setEmbedBranding] = useState(true);

  // Voice Picker filters inside Studio tab
  const [voiceEngineFilter, setVoiceEngineFilter] = useState<"all" | "kokoro" | "piper" | "system">("all");
  const [voiceLangFilter, setVoiceLangFilter] = useState<string>("all");
  const [voiceSearch, setVoiceSearch] = useState<string>("");

  const [synthesizing, setSynthesizing] = useState(false);
  const [previewResult, setPreviewResult] = useState<TtsResult | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const loadVoicesAndModels = useCallback(
    async (refreshRemote = false, overrideBaseUrl?: string) => {
      if (refreshRemote) setRefreshingCatalog(true);
      const activeBase = (overrideBaseUrl ?? modelsBaseUrl).trim() || DEFAULT_MODELS_BASE_URL;
      try {
        const [vList, mList] = await Promise.all([
          invoke<TtsVoiceInfo[]>("tts_list_voices"),
          invoke<AiModelStatus[]>("ai_list_models", {
            category: null,
            refreshRemote,
            baseUrl: activeBase,
          }),
        ]);
        setVoices(vList);
        setModels(mList);
        setVoiceId((cur) => {
          if (cur && vList.some((v) => v.id === cur)) return cur;
          const installedNeural = vList.find(
            (v) => (v.engine === "kokoro" || v.engine === "piper") && v.installed
          );
          if (installedNeural) return installedNeural.id;
          const firstSys = vList.find((v) => v.engine === "system");
          return firstSys?.id ?? "";
        });
        if (refreshRemote) {
          setNotice(`Refreshed AI model catalog from ${activeBase}`);
        }
      } catch (err) {
        setError(`Failed to load voices/models: ${String(err)}`);
      } finally {
        setRefreshingCatalog(false);
      }
    },
    [modelsBaseUrl]
  );

  useEffect(() => {
    void loadVoicesAndModels(false);
  }, [loadVoicesAndModels]);

  // If opened with an initial PDF (PDF -> Audiobook), load its text automatically
  useEffect(() => {
    if (!initialPdfPath) return;
    setError(null);
    invoke<string>("tts_read_script_file", { path: initialPdfPath })
      .then((extracted) => {
        if (extracted.trim()) {
          setText(extracted);
          setNotice(`Loaded text from ${initialPdfPath.split(/[\\/]/).pop()}`);
        } else {
          setError("No selectable text found in this PDF.");
        }
      })
      .catch((err) => setError(`Failed to read PDF: ${String(err)}`));
  }, [initialPdfPath]);

  const installedVoices = useMemo(
    () => voices.filter((v) => v.installed),
    [voices]
  );

  const availableVoiceLangs = useMemo(() => {
    const langs = new Set<string>();
    for (const v of installedVoices) {
      if (v.language) langs.add(v.language);
    }
    return Array.from(langs).sort();
  }, [installedVoices]);

  const filteredStudioVoices = useMemo(() => {
    const q = voiceSearch.trim().toLowerCase();
    return installedVoices.filter((v) => {
      if (voiceEngineFilter !== "all" && v.engine !== voiceEngineFilter) return false;
      if (voiceLangFilter !== "all" && v.language !== voiceLangFilter) return false;
      if (
        q &&
        !v.name.toLowerCase().includes(q) &&
        !v.id.toLowerCase().includes(q) &&
        !v.language.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [installedVoices, voiceEngineFilter, voiceLangFilter, voiceSearch]);

  const filteredModels = useMemo(
    () =>
      models.filter((m) =>
        modelFilter === "all" ? true : m.spec.category === modelFilter
      ),
    [models, modelFilter]
  );

  const totalInstalledBytes = useMemo(
    () => models.reduce((acc, m) => acc + (m.installed ? m.installedBytes : 0), 0),
    [models]
  );

  const wordCount = useMemo(
    () => text.trim().split(/\s+/).filter(Boolean).length,
    [text]
  );
  const estDurationSecs = useMemo(
    () => (wordCount > 0 ? wordCount / (2.6 * Math.max(0.5, speed)) : 0),
    [wordCount, speed]
  );

  const handleLoadScriptFile = async () => {
    const picked = await open({
      title: "Load Script or Document (.txt, .md, .srt, .pdf)",
      multiple: false,
      filters: [{ name: "Scripts & PDF", extensions: ["txt", "md", "srt", "pdf"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setError(null);
    try {
      const content = await invoke<string>("tts_read_script_file", { path: picked });
      if (!content.trim()) {
        setError("Selected file had no readable text.");
        return;
      }
      setText(content);
      setNotice(`Loaded script from ${picked.split(/[\\/]/).pop()}`);
    } catch (err) {
      setError(`Could not read file: ${String(err)}`);
    }
  };

  const buildOptions = (
    overrideFmt?: TtsAudioFormat,
    overrideVoiceId?: string
  ): TtsOptions => {
    const activeVid = overrideVoiceId ?? voiceId;
    const selectedVoice = voices.find((v) => v.id === activeVid);
    const resolvedEngine: TtsEngineKind =
      overrideVoiceId
        ? selectedVoice?.engine ?? "auto"
        : engine === "auto"
        ? selectedVoice?.engine === "kokoro" && selectedVoice.installed
          ? "kokoro"
          : selectedVoice?.engine === "piper" && selectedVoice.installed
          ? "piper"
          : "system"
        : engine;
    return {
      text,
      engine: resolvedEngine,
      voiceId: activeVid || null,
      speed,
      pitchSemitones,
      format: overrideFmt ?? format,
      normalizeLufs,
      generateSrt,
      branding: {
        ...DEFAULT_BRANDING,
        embedWandelBranding: embedBranding,
      },
    };
  };

  const handlePreview = async (overrideVoiceId?: string) => {
    if (!text.trim()) {
      setError("Enter some text to synthesize.");
      return;
    }
    setSynthesizing(true);
    setError(null);
    setNotice(null);
    try {
      const res = await invoke<TtsResult>("tts_synthesize", {
        options: buildOptions("wav", overrideVoiceId),
        outputPath: null,
      });
      setPreviewResult(res);
      setNotice(
        `Preview ready (${res.durationSecs.toFixed(1)}s via ${res.engineUsed}: ${res.voiceUsed})`
      );
    } catch (err) {
      setError(`Synthesis failed: ${String(err)}`);
    } finally {
      setSynthesizing(false);
    }
  };

  const handleExportOrInsert = async () => {
    if (!text.trim()) {
      setError("Enter some text to synthesize.");
      return;
    }
    if (onInsertToTimeline) {
      setSynthesizing(true);
      setError(null);
      try {
        const res = await invoke<TtsResult>("tts_synthesize", {
          options: buildOptions("wav"),
          outputPath: null,
        });
        onInsertToTimeline(res, text, addCaptionsToTimeline);
        onClose();
      } catch (err) {
        setError(`Voiceover generation failed: ${String(err)}`);
      } finally {
        setSynthesizing(false);
      }
      return;
    }

    const dest = await save({
      title: "Export Offline Voiceover / Audiobook",
      defaultPath: `wandel-voiceover.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!dest) return;
    setSynthesizing(true);
    setError(null);
    setNotice(null);
    try {
      const res = await invoke<TtsResult>("tts_synthesize", {
        options: buildOptions(format),
        outputPath: dest,
      });
      setPreviewResult(res);
      const msg = `Exported ${res.durationSecs.toFixed(1)}s audio (${formatBytes(res.outputBytes)})${
        res.srtPath ? " + synced .srt" : ""
      }`;
      setNotice(msg);
      onStatus?.(msg);
      await revealItemInDir(res.outputPath);
    } catch (err) {
      setError(`Export failed: ${String(err)}`);
    } finally {
      setSynthesizing(false);
    }
  };

  const handleDownloadModel = async (modelId: string) => {
    if (downloadingId) return;
    setDownloadingId(modelId);
    setError(null);
    setNotice(null);
    const channel = new Channel<ModelDownloadProgress>();
    channel.onmessage = (ev) => {
      setDownloadProgress(ev);
    };
    try {
      const status = await invoke<AiModelStatus>("ai_download_model", {
        modelId,
        baseUrl: modelsBaseUrl.trim() || DEFAULT_MODELS_BASE_URL,
        onProgress: channel,
      });
      setNotice(`${status.spec.name} downloaded and ready offline.`);
      await loadVoicesAndModels(false);
    } catch (err) {
      const msg = String(err);
      if (msg.toLowerCase().includes("cancelled")) {
        setNotice("Download paused. Click Resume anytime to continue where you left off.");
      } else {
        setError(`Download failed: ${msg}`);
      }
      await loadVoicesAndModels(false);
    } finally {
      setDownloadingId(null);
      setDownloadProgress(null);
    }
  };

  const handleCancelDownload = async () => {
    try {
      await invoke("ai_cancel_download");
    } catch {
      // ignore
    }
  };

  const handleDeleteModel = async (modelId: string, name: string) => {
    setError(null);
    try {
      const freed = await invoke<number>("ai_delete_model", { modelId });
      setNotice(`Removed ${name} (freed ${formatBytes(freed)})`);
      await loadVoicesAndModels(false);
    } catch (err) {
      setError(`Delete failed: ${String(err)}`);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4">
      <div className="flex h-[86vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-zinc-800 bg-zinc-950 text-zinc-100 shadow-2xl">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-900/90 px-4 py-2.5 shrink-0">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-indigo-500/20 text-indigo-400">
              <Mic className="h-4 w-4" />
            </div>
            <div className="min-w-0">
              <h2 className="truncate text-sm font-semibold text-zinc-100">
                {onInsertToTimeline
                  ? "Add Offline Voiceover (TTS) to Timeline"
                  : "Wandel Offline Voiceover (TTS) & AI Models"}
              </h2>
              <p className="truncate text-[10px] text-zinc-400">
                100% Private Local Speech | On-Demand Models via{" "}
                {modelsBaseUrl.replace(/^https?:\/\//, "")}
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <div className="flex rounded-lg border border-zinc-700 bg-zinc-900 p-0.5 text-xs shrink-0">
              <button
                type="button"
                onClick={() => setActiveTab("studio")}
                className={`inline-flex items-center gap-1.5 whitespace-nowrap shrink-0 rounded-md px-2.5 py-1 font-medium cursor-pointer ${
                  activeTab === "studio"
                    ? "bg-indigo-600 text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <AudioLines className="h-3.5 w-3.5 shrink-0" />
                Voiceover Studio
              </button>
              <button
                type="button"
                onClick={() => setActiveTab("models")}
                className={`inline-flex items-center gap-1.5 whitespace-nowrap shrink-0 rounded-md px-2.5 py-1 font-medium cursor-pointer ${
                  activeTab === "models"
                    ? "bg-indigo-600 text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                <Brain className="h-3.5 w-3.5 shrink-0" />
                AI Models (TTS &amp; LLMs)
                {downloadingId && (
                  <Loader2 className="h-3 w-3 animate-spin text-amber-300 shrink-0" />
                )}
              </button>
            </div>

            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100 shrink-0 cursor-pointer"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Status / Active Global Download Progress Banner */}
        {(error || notice || downloadProgress) && (
          <div className="border-b border-zinc-800 bg-zinc-900/70 px-5 py-2 text-xs space-y-1.5">
            {downloadProgress && (
              <div className="space-y-1">
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="flex items-center gap-1.5 font-medium text-indigo-300">
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    <span className="uppercase text-[10px] rounded bg-indigo-500/20 px-1.5 py-0.5">
                      {downloadProgress.category}
                    </span>
                    {downloadProgress.fileName}
                    <span className="text-zinc-400">
                      ({downloadProgress.stage.replace("_", " ")})
                    </span>
                  </span>
                  <div className="flex items-center gap-2 font-mono text-[10px] text-zinc-300">
                    <span>{downloadProgress.percent.toFixed(1)}%</span>
                    <span>
                      {formatBytes(downloadProgress.downloadedBytes)} /{" "}
                      {formatBytes(downloadProgress.totalBytes)}
                    </span>
                    {downloadProgress.speedBytesPerSec > 0 && (
                      <span className="text-emerald-300">
                        {(downloadProgress.speedBytesPerSec / 1_048_576).toFixed(1)} MB/s
                      </span>
                    )}
                    {downloadProgress.etaSecs != null && downloadProgress.etaSecs > 0 && (
                      <span className="text-amber-300">
                        {formatEta(downloadProgress.etaSecs)}
                      </span>
                    )}
                    <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[9px] text-zinc-400">
                      {downloadProgress.activeMirror}
                    </span>
                    <button
                      type="button"
                      onClick={() => void handleCancelDownload()}
                      className="inline-flex items-center gap-1 rounded bg-red-600/80 px-1.5 py-0.5 text-[10px] font-sans font-semibold text-white hover:bg-red-500 cursor-pointer"
                    >
                      <PauseCircle className="h-3 w-3" />
                      Pause
                    </button>
                  </div>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
                  <div
                    className="h-full bg-gradient-to-r from-indigo-500 to-cyan-400 transition-all duration-150"
                    style={{ width: `${Math.min(100, Math.max(0, downloadProgress.percent))}%` }}
                  />
                </div>
              </div>
            )}
            {error && <div className="text-red-400">{error}</div>}
            {notice && !error && <div className="text-emerald-400">{notice}</div>}
          </div>
        )}

        {/* TAB 1: Voiceover / TTS Studio */}
        {activeTab === "studio" ? (
          <div className="flex flex-1 min-h-0 flex-col md:flex-row overflow-hidden">
            {/* Left: Script Editor */}
            <div className="flex flex-1 flex-col border-b md:border-b-0 md:border-r border-zinc-800 p-4 gap-3 min-h-0">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2 text-xs text-zinc-300 font-semibold">
                  <FileText className="h-3.5 w-3.5 text-indigo-400" />
                  Narration Script
                </div>
                <div className="flex items-center gap-2">
                  <span className="font-mono text-[10px] text-zinc-400">
                    {wordCount} words · ~{estDurationSecs.toFixed(1)}s
                  </span>
                  <button
                    type="button"
                    onClick={() => void handleLoadScriptFile()}
                    className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-zinc-200 hover:bg-zinc-700 cursor-pointer"
                  >
                    <FileText className="h-3 w-3 text-amber-400 shrink-0" />
                    Load .txt / .md / .pdf
                  </button>
                </div>
              </div>

              <textarea
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="Type or paste your voiceover script, or click 'Load .txt / .md / .pdf' to turn a PDF into an audiobook..."
                className="flex-1 w-full resize-none rounded-xl border border-zinc-800 bg-zinc-900/70 p-3.5 text-sm leading-relaxed text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
              />

              {/* Live Audio Preview Player */}
              {previewResult && (
                <div className="flex items-center justify-between gap-3 rounded-xl border border-emerald-500/30 bg-emerald-950/20 px-3 py-2">
                  <div className="flex items-center gap-2 text-xs text-emerald-300 shrink-0">
                    <Volume2 className="h-4 w-4" />
                    <span>
                      {previewResult.durationSecs.toFixed(1)}s · {previewResult.voiceUsed}
                    </span>
                  </div>
                  <audio
                    key={previewResult.outputPath}
                    src={convertFileSrc(previewResult.outputPath)}
                    controls
                    autoPlay
                    className="h-8 flex-1 max-w-md"
                  />
                </div>
              )}
            </div>

            {/* Right: Visual Voice Picker & Mastering Controls (with permanently visible sticky Export footer) */}
            <div className="w-full md:w-96 shrink-0 flex flex-col min-h-0 overflow-hidden bg-zinc-900/30">
              <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-3.5">
              <div className="space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <label className="text-[11px] font-semibold text-zinc-200 truncate">
                    Choose Voice ({filteredStudioVoices.length} / {installedVoices.length} Ready)
                  </label>
                  <button
                    type="button"
                    onClick={() => {
                      setModelFilter("tts");
                      setActiveTab("models");
                    }}
                    className="text-[10px] font-medium whitespace-nowrap shrink-0 text-indigo-400 hover:text-indigo-300 cursor-pointer"
                  >
                    + Download More
                  </button>
                </div>

                {/* Engine Filter Pills */}
                <div className="flex flex-wrap items-center gap-1">
                  {(
                    [
                      ["all", "All"],
                      ["kokoro", "Kokoro HD"],
                      ["piper", "Piper"],
                      ["system", "OS Instant"],
                    ] as const
                  ).map(([key, label]) => (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setVoiceEngineFilter(key)}
                      className={`whitespace-nowrap shrink-0 rounded-md px-2 py-0.5 text-[10px] font-medium cursor-pointer ${
                        voiceEngineFilter === key
                          ? "bg-indigo-600 text-white"
                          : "bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>

                {/* Search + Language Filter */}
                <div className="flex items-center gap-1.5">
                  <div className="relative flex-1">
                    <Search className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 h-3 w-3 text-zinc-500" />
                    <input
                      type="text"
                      value={voiceSearch}
                      onChange={(e) => setVoiceSearch(e.target.value)}
                      placeholder="Search voices (Heart, Adam, Emma...)"
                      className="w-full rounded-lg border border-zinc-800 bg-zinc-900 pl-6 pr-2 py-1 text-[11px] text-zinc-100 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
                    />
                  </div>
                  <select
                    value={voiceLangFilter}
                    onChange={(e) => setVoiceLangFilter(e.target.value)}
                    className="rounded-lg border border-zinc-800 bg-zinc-900 px-2 py-1 text-[11px] text-zinc-200"
                    title="Filter voices by language"
                  >
                    <option value="all">All Langs</option>
                    {availableVoiceLangs.map((lang) => (
                      <option key={lang} value={lang}>
                        {lang}
                      </option>
                    ))}
                  </select>
                </div>

                {/* Scrollable Interactive Voice Cards */}
                <div className="max-h-52 overflow-y-auto space-y-1 pr-1 rounded-xl border border-zinc-800/80 bg-zinc-950/60 p-1.5">
                  {filteredStudioVoices.length === 0 ? (
                    <div className="py-4 text-center text-[11px] text-zinc-500">
                      No matching ready voices.{" "}
                      <button
                        type="button"
                        onClick={() => {
                          setModelFilter("tts");
                          setActiveTab("models");
                        }}
                        className="text-indigo-400 underline cursor-pointer"
                      >
                        Download in AI Models
                      </button>
                    </div>
                  ) : (
                    filteredStudioVoices.map((v) => {
                      const isSel = v.id === voiceId;
                      return (
                        <div
                          key={v.id}
                          onClick={() => {
                            setVoiceId(v.id);
                            setEngine("auto");
                          }}
                          className={`flex items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 cursor-pointer transition ${
                            isSel
                              ? "border-indigo-400 bg-indigo-600/20 text-white"
                              : "border-zinc-800/80 bg-zinc-900/70 text-zinc-300 hover:border-zinc-700 hover:bg-zinc-900"
                          }`}
                        >
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-[11px] font-semibold">{v.name}</div>
                            <div className="flex items-center gap-1.5 text-[9px] text-zinc-400">
                              <span
                                className={`rounded px-1 py-0.2 font-bold uppercase ${
                                  v.engine === "kokoro"
                                    ? "bg-violet-500/25 text-violet-300"
                                    : v.engine === "piper"
                                    ? "bg-cyan-500/20 text-cyan-300"
                                    : "bg-zinc-800 text-zinc-400"
                                }`}
                              >
                                {v.engine === "kokoro"
                                  ? "Kokoro"
                                  : v.engine === "piper"
                                  ? "Piper"
                                  : "OS"}
                              </span>
                              <span>{v.language}</span>
                            </div>
                          </div>
                          <button
                            type="button"
                            disabled={synthesizing}
                            onClick={(e) => {
                              e.stopPropagation();
                              setVoiceId(v.id);
                              setEngine("auto");
                              void handlePreview(v.id);
                            }}
                            title={`Play preview with ${v.name}`}
                            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-zinc-700 bg-zinc-800 text-emerald-400 hover:bg-emerald-600 hover:text-white hover:border-emerald-500 disabled:opacity-40 cursor-pointer"
                          >
                            <Play className="h-3 w-3 ml-0.5" />
                          </button>
                        </div>
                      );
                    })
                  )}
                </div>
              </div>

              <div className="space-y-1">
                <label className="text-[11px] text-zinc-400">Engine Mode</label>
                <select
                  value={engine}
                  onChange={(e) => setEngine(e.target.value as TtsEngineKind)}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100"
                >
                  <option value="auto">Auto (Match Selected Voice)</option>
                  <option value="system">Native OS Voice (Instant)</option>
                  <option value="kokoro">Kokoro-82M Neural (Studio HD)</option>
                  <option value="piper">Piper Neural ONNX (Multilingual)</option>
                </select>
              </div>

              <label className="flex flex-col gap-1 text-[11px]">
                <span className="flex justify-between text-zinc-300">
                  <span>Speaking Speed</span>
                  <span className="font-mono text-indigo-300">{speed.toFixed(2)}x</span>
                </span>
                <input
                  type="range"
                  min={0.5}
                  max={2.0}
                  step={0.05}
                  value={speed}
                  onChange={(e) => setSpeed(Number(e.target.value))}
                  className="accent-indigo-500"
                />
              </label>

              <label className="flex flex-col gap-1 text-[11px]">
                <span className="flex justify-between text-zinc-300">
                  <span>Pitch Shift</span>
                  <span className="font-mono text-indigo-300">
                    {pitchSemitones > 0 ? `+${pitchSemitones}` : pitchSemitones} st
                  </span>
                </span>
                <input
                  type="range"
                  min={-6}
                  max={6}
                  step={0.5}
                  value={pitchSemitones}
                  onChange={(e) => setPitchSemitones(Number(e.target.value))}
                  className="accent-indigo-500"
                />
              </label>

              {!onInsertToTimeline && (
                <div className="space-y-1">
                  <label className="text-[11px] text-zinc-400">Export Format</label>
                  <select
                    value={format}
                    onChange={(e) => setFormat(e.target.value as TtsAudioFormat)}
                    className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-100"
                  >
                    <option value="mp3">MP3 (192 kbps)</option>
                    <option value="m4a">M4A (AAC Audiobook)</option>
                    <option value="wav">WAV (Uncompressed PCM)</option>
                    <option value="flac">FLAC (Lossless)</option>
                    <option value="ogg">OGG (Vorbis)</option>
                  </select>
                </div>
              )}

              <div className="space-y-2 border-t border-zinc-800 pt-3 text-xs text-zinc-300">
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={normalizeLufs}
                    onChange={(e) => setNormalizeLufs(e.target.checked)}
                  />
                  <span>Loudness Normalize (-16 LUFS)</span>
                </label>

                {onInsertToTimeline ? (
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={addCaptionsToTimeline}
                      onChange={(e) => setAddCaptionsToTimeline(e.target.checked)}
                    />
                    <span>Also Add Synced Captions to Track T1</span>
                  </label>
                ) : (
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={generateSrt}
                      onChange={(e) => setGenerateSrt(e.target.checked)}
                    />
                    <span>Also Save Synced .srt Subtitles</span>
                  </label>
                )}

                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={embedBranding}
                    onChange={(e) => setEmbedBranding(e.target.checked)}
                  />
                  <span>Embed Wandel © Metadata</span>
                </label>
              </div>
              </div>

              {/* Pinned Bottom Action Bar (Always visible, never hidden by scroll) */}
              <div className="shrink-0 border-t border-zinc-800 bg-zinc-950/95 p-3 flex items-center gap-2">
                <button
                  type="button"
                  disabled={synthesizing || !text.trim()}
                  onClick={() => void handlePreview()}
                  className="flex-1 inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-xl border border-zinc-700 bg-zinc-800 px-3 py-2 text-xs font-semibold text-zinc-100 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                >
                  {synthesizing ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
                  ) : (
                    <Play className="h-3.5 w-3.5 text-emerald-400 shrink-0" />
                  )}
                  Preview
                </button>
                <button
                  type="button"
                  disabled={synthesizing || !text.trim()}
                  onClick={() => void handleExportOrInsert()}
                  className="flex-1 inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-xl bg-indigo-600 px-3 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
                >
                  {synthesizing ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
                  ) : (
                    <Sparkles className="h-3.5 w-3.5 shrink-0" />
                  )}
                  {onInsertToTimeline ? "Add to Timeline" : `Export ${format.toUpperCase()}`}
                </button>
              </div>
            </div>
          </div>
        ) : (
          /* TAB 2: Unified On-Demand AI Model Manager (TTS Voices + Local GGUF LLMs) */
          <div className="flex flex-1 min-h-0 flex-col overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-900/50 px-5 py-2.5 text-xs">
              <div className="flex items-center gap-1.5">
                {(["all", "tts", "llm"] as const).map((cat) => (
                  <button
                    key={cat}
                    type="button"
                    onClick={() => setModelFilter(cat)}
                    className={`whitespace-nowrap shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium cursor-pointer ${
                      modelFilter === cat
                        ? "bg-indigo-600 text-white"
                        : "bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    {cat === "all"
                      ? "All Models"
                      : cat === "tts"
                      ? "Neural TTS Voices"
                      : "Local LLMs (GGUF)"}
                  </button>
                ))}
              </div>
              <div className="flex items-center gap-3">
                <span className="inline-flex items-center gap-1 text-[11px] text-zinc-400">
                  <HardDrive className="h-3.5 w-3.5 text-indigo-400" />
                  Stored locally: <strong className="text-zinc-200">{formatBytes(totalInstalledBytes)}</strong>
                </span>
                <button
                  type="button"
                  disabled={refreshingCatalog}
                  onClick={() => void loadVoicesAndModels(true)}
                  className="inline-flex items-center gap-1 whitespace-nowrap shrink-0 rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1 text-[11px] text-zinc-200 hover:bg-zinc-700 disabled:opacity-40 cursor-pointer"
                  title="Fetch latest model manifest from wandel.meghrazchi.com"
                >
                  <RefreshCw className={`h-3 w-3 ${refreshingCatalog ? "animate-spin" : ""}`} />
                  Refresh Catalog
                </button>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2 border-b border-zinc-800/80 bg-zinc-950/80 px-5 py-2 text-[11px]">
              <span className="text-zinc-400 shrink-0 font-medium">Download Source URL:</span>
              <input
                type="url"
                value={modelsBaseUrlDraft}
                onChange={(e) => setModelsBaseUrlDraft(e.target.value)}
                placeholder={DEFAULT_MODELS_BASE_URL}
                className="flex-1 min-w-[220px] rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 py-1 font-mono text-[11px] text-zinc-200 placeholder:text-zinc-500 focus:border-indigo-500 focus:outline-none"
              />
              <button
                type="button"
                onClick={() => {
                  const cleaned =
                    modelsBaseUrlDraft.trim().replace(/\/+$/, "") || DEFAULT_MODELS_BASE_URL;
                  setModelsBaseUrl(cleaned);
                  setModelsBaseUrlDraft(cleaned);
                  try {
                    localStorage.setItem(MODELS_BASE_URL_KEY, cleaned);
                  } catch {
                    // ignore
                  }
                  void loadVoicesAndModels(true, cleaned);
                }}
                className="whitespace-nowrap shrink-0 rounded-lg bg-indigo-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-indigo-500 cursor-pointer"
              >
                Apply &amp; Refresh
              </button>
              {modelsBaseUrl !== DEFAULT_MODELS_BASE_URL && (
                <button
                  type="button"
                  onClick={() => {
                    setModelsBaseUrl(DEFAULT_MODELS_BASE_URL);
                    setModelsBaseUrlDraft(DEFAULT_MODELS_BASE_URL);
                    try {
                      localStorage.removeItem(MODELS_BASE_URL_KEY);
                    } catch {
                      // ignore
                    }
                    void loadVoicesAndModels(false, DEFAULT_MODELS_BASE_URL);
                  }}
                  className="rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 text-[11px] text-zinc-300 hover:bg-zinc-700 cursor-pointer"
                >
                  Reset
                </button>
              )}
            </div>

            <div className="flex-1 overflow-y-auto p-5 grid grid-cols-1 md:grid-cols-2 gap-3">
              {filteredModels.map((m) => {
                const isActiveDl = downloadingId === m.spec.id;
                const activeProg = isActiveDl ? downloadProgress : null;
                const hasPartial = !m.installed && m.partialBytes > 0;
                const partialPct =
                  hasPartial && m.spec.totalSizeBytes > 0
                    ? Math.min(99, (m.partialBytes / m.spec.totalSizeBytes) * 100)
                    : 0;
                return (
                  <div
                    key={m.spec.id}
                    className={`flex flex-col justify-between gap-2.5 rounded-xl border p-3.5 ${
                      m.installed
                        ? "border-emerald-500/40 bg-emerald-950/15"
                        : isActiveDl
                        ? "border-indigo-500/60 bg-indigo-950/20"
                        : "border-zinc-800 bg-zinc-900/60"
                    }`}
                  >
                    <div className="space-y-1">
                      <div className="flex items-start justify-between gap-2">
                        <div>
                          <div className="flex items-center gap-1.5">
                            <span
                              className={`rounded px-1.5 py-0.5 text-[9px] font-bold uppercase ${
                                m.spec.category === "tts"
                                  ? "bg-cyan-500/20 text-cyan-300"
                                  : "bg-violet-500/20 text-violet-300"
                              }`}
                            >
                              {m.spec.category === "tts" ? `TTS · ${m.spec.mode}` : `LLM · ${m.spec.mode}`}
                            </span>
                            <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[9px] text-zinc-300">
                              {m.spec.language}
                            </span>
                          </div>
                          <h4 className="mt-1 text-xs font-semibold text-zinc-100">
                            {m.spec.name}
                          </h4>
                        </div>
                        <span className="font-mono text-[10px] text-zinc-400 shrink-0">
                          {formatBytes(m.spec.totalSizeBytes)}
                        </span>
                      </div>
                      <p className="text-[11px] text-zinc-400 leading-snug">
                        {m.spec.description}
                      </p>
                    </div>

                    {/* Per-Card Live Download Progress Bar */}
                    {isActiveDl && activeProg && (
                      <div className="space-y-1 rounded-lg bg-zinc-950/80 p-2 border border-indigo-500/30">
                        <div className="flex items-center justify-between text-[10px] font-mono">
                          <span className="text-indigo-300 capitalize">
                            {activeProg.stage.replace("_", " ")} · {activeProg.percent.toFixed(1)}%
                          </span>
                          <span className="text-zinc-300">
                            {formatBytes(activeProg.downloadedBytes)} / {formatBytes(activeProg.totalBytes)}
                          </span>
                        </div>
                        <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
                          <div
                            className="h-full bg-indigo-500 transition-all duration-150"
                            style={{ width: `${Math.min(100, Math.max(0, activeProg.percent))}%` }}
                          />
                        </div>
                        <div className="flex items-center justify-between text-[9px] text-zinc-400 font-mono">
                          <span>
                            {activeProg.speedBytesPerSec > 0
                              ? `${(activeProg.speedBytesPerSec / 1_048_576).toFixed(1)} MB/s`
                              : "Connecting..."}
                          </span>
                          <span>{formatEta(activeProg.etaSecs)}</span>
                          <span>{activeProg.activeMirror}</span>
                        </div>
                      </div>
                    )}

                    {/* Partial Saved Progress Indicator (HTTP Range Resume) */}
                    {!isActiveDl && hasPartial && (
                      <div className="space-y-1">
                        <div className="flex justify-between text-[10px] text-amber-300 font-mono">
                          <span>Paused ({partialPct.toFixed(0)}%)</span>
                          <span>{formatBytes(m.partialBytes)} saved</span>
                        </div>
                        <div className="h-1 w-full overflow-hidden rounded-full bg-zinc-800">
                          <div
                            className="h-full bg-amber-400"
                            style={{ width: `${partialPct}%` }}
                          />
                        </div>
                      </div>
                    )}

                    <div className="flex items-center justify-between gap-2 pt-1">
                      {m.installed ? (
                        <>
                          <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-emerald-400">
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            Ready Offline
                          </span>
                          <div className="flex items-center gap-1.5">
                            {m.spec.category === "tts" && (
                              <button
                                type="button"
                                onClick={() => {
                                  if (m.spec.mode === "kokoro") {
                                    setVoiceId("kokoro:af_heart");
                                    setEngine("kokoro");
                                  } else {
                                    setVoiceId(m.spec.id);
                                    setEngine("piper");
                                  }
                                  setActiveTab("studio");
                                }}
                                className="rounded-lg bg-indigo-600/25 border border-indigo-500/40 px-2.5 py-1 text-[11px] font-medium text-indigo-200 hover:bg-indigo-600/40 cursor-pointer"
                              >
                                Use Voice
                              </button>
                            )}
                            <button
                              type="button"
                              onClick={() => void handleDeleteModel(m.spec.id, m.spec.name)}
                              className="inline-flex items-center gap-1 rounded-lg border border-red-500/30 bg-red-500/10 px-2 py-1 text-[11px] text-red-300 hover:bg-red-500/20 cursor-pointer"
                              title="Delete model from disk"
                            >
                              <Trash2 className="h-3 w-3" />
                              Delete
                            </button>
                          </div>
                        </>
                      ) : isActiveDl ? (
                        <button
                          type="button"
                          onClick={() => void handleCancelDownload()}
                          className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-red-600/90 px-3 py-1.5 text-xs font-semibold text-white hover:bg-red-500 cursor-pointer"
                        >
                          <PauseCircle className="h-3.5 w-3.5" />
                          Pause Download (Keep Progress)
                        </button>
                      ) : (
                        <div className="flex w-full items-center gap-1.5">
                          <button
                            type="button"
                            disabled={downloadingId !== null}
                            onClick={() => void handleDownloadModel(m.spec.id)}
                            className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
                          >
                            <Download className="h-3.5 w-3.5" />
                            {hasPartial
                              ? `Resume (${formatBytes(m.partialBytes)} saved)`
                              : `Download (${formatBytes(m.spec.totalSizeBytes)})`}
                          </button>
                          {hasPartial && (
                            <button
                              type="button"
                              onClick={() => void handleDeleteModel(m.spec.id, m.spec.name)}
                              className="rounded-lg border border-zinc-700 bg-zinc-800 p-1.5 text-zinc-400 hover:text-red-300 cursor-pointer"
                              title="Discard partial download"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
