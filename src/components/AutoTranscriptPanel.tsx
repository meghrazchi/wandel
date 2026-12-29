import { useCallback, useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { AudioLines, Download, Loader2 } from "lucide-react";
import {
  AiModelStatus,
  ModelDownloadProgress,
  SubtitleCue,
  TranscribeOptions,
  TranscribeProgress,
  TranscriptResult,
  formatBytes,
} from "../types";
import { getModelsBaseUrl } from "../aiModels";

/** Mirrors `WHISPER_LANGUAGES` in the Rust engine. */
const LANGUAGES: [string, string][] = [
  ["", "Auto-detect"],
  ["en", "English"],
  ["de", "German"],
  ["fr", "French"],
  ["es", "Spanish"],
  ["it", "Italian"],
  ["pt", "Portuguese"],
  ["nl", "Dutch"],
  ["sv", "Swedish"],
  ["pl", "Polish"],
  ["tr", "Turkish"],
  ["ru", "Russian"],
  ["uk", "Ukrainian"],
  ["fa", "Persian"],
  ["ar", "Arabic"],
  ["hi", "Hindi"],
  ["zh", "Chinese"],
  ["ja", "Japanese"],
  ["ko", "Korean"],
];

const RECOMMENDED_MODEL = "whisper-base";

export interface TranscriptJob {
  path: string;
  startSecs?: number;
  endSecs?: number;
}

interface AutoTranscriptPanelProps {
  /** Media to transcribe, one after the other. */
  jobs: TranscriptJob[];
  /** Longest cue in characters. */
  maxChars?: number;
  /** Shown while `jobs` is empty. */
  emptyHint: string;
  /** Receives the cues of each job, in source time. A skipped job yields an empty list. */
  onTranscribed: (cuesPerJob: SubtitleCue[][]) => void;
}

export function AutoTranscriptPanel({
  jobs,
  maxChars = 84,
  emptyHint,
  onTranscribed,
}: AutoTranscriptPanelProps) {
  const [models, setModels] = useState<AiModelStatus[]>([]);
  const [modelId, setModelId] = useState(RECOMMENDED_MODEL);
  const [language, setLanguage] = useState("");
  const [translate, setTranslate] = useState(false);
  const [download, setDownload] = useState<ModelDownloadProgress | null>(null);
  const [busy, setBusy] = useState<"download" | "transcribe" | null>(null);
  const [percent, setPercent] = useState(0);
  const [latestText, setLatestText] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const cancelled = useRef(false);
  const busyRef = useRef(busy);
  busyRef.current = busy;

  const loadModels = useCallback(async (): Promise<AiModelStatus[]> => {
    const list = await invoke<AiModelStatus[]>("ai_list_models", {
      category: "stt",
      refreshRemote: false,
      baseUrl: getModelsBaseUrl(),
    });
    setModels(list);
    return list;
  }, []);

  useEffect(() => {
    loadModels()
      .then((list) => {
        const ready = list.filter((m) => m.installed);
        if (ready.length > 0 && !ready.some((m) => m.spec.id === RECOMMENDED_MODEL)) {
          setModelId(ready[ready.length - 1].spec.id);
        }
      })
      .catch((err) => setMessage(`Could not load speech models: ${String(err)}`));
  }, [loadModels]);

  // Stop background work when the panel is closed.
  useEffect(
    () => () => {
      cancelled.current = true;
      if (busyRef.current === "transcribe") void invoke("cancel_transcription").catch(() => {});
      if (busyRef.current === "download") void invoke("ai_cancel_download").catch(() => {});
    },
    []
  );

  const model = models.find((m) => m.spec.id === modelId);
  const ready = Boolean(model?.installed && model.runtimeInstalled);

  const handleDownload = async () => {
    cancelled.current = false;
    setBusy("download");
    setMessage(null);
    const channel = new Channel<ModelDownloadProgress>();
    channel.onmessage = setDownload;
    try {
      await invoke("ai_download_model", {
        modelId,
        baseUrl: getModelsBaseUrl(),
        onProgress: channel,
      });
    } catch (err) {
      setMessage(
        cancelled.current
          ? "Download paused. It continues where it stopped."
          : `Download failed: ${String(err)}`
      );
    } finally {
      await loadModels().catch(() => {});
      setBusy(null);
      setDownload(null);
    }
  };

  const handleTranscribe = async () => {
    cancelled.current = false;
    setBusy("transcribe");
    setMessage(null);
    setPercent(0);
    setLatestText("");
    const results: SubtitleCue[][] = [];
    const failures: string[] = [];
    for (let i = 0; i < jobs.length && !cancelled.current; i++) {
      const channel = new Channel<TranscribeProgress>();
      channel.onmessage = (ev) => {
        setPercent(((i + ev.percent / 100) / jobs.length) * 100);
        if (ev.latestText) setLatestText(ev.latestText);
      };
      const options: TranscribeOptions = {
        modelId,
        language: language || null,
        translateToEnglish: translate,
        startSecs: jobs[i].startSecs ?? 0,
        endSecs: jobs[i].endSecs ?? null,
        maxChars,
      };
      try {
        const res = await invoke<TranscriptResult>("transcribe_media", {
          path: jobs[i].path,
          options,
          onProgress: channel,
        });
        results.push(res.cues);
      } catch (err) {
        results.push([]);
        failures.push(String(err));
      }
    }
    setBusy(null);
    if (cancelled.current) {
      setMessage("Transcription cancelled.");
      return;
    }
    if (results.some((cues) => cues.length > 0)) {
      setMessage(
        failures.length > 0 ? `${failures.length} source(s) were skipped: ${failures[0]}` : null
      );
      onTranscribed(results);
    } else {
      setMessage(failures[0] ?? "No speech was found.");
    }
  };

  const handleCancel = () => {
    cancelled.current = true;
    void invoke(busy === "download" ? "ai_cancel_download" : "cancel_transcription").catch(
      () => {}
    );
  };

  const shownPercent = busy === "download" ? download?.percent ?? 0 : percent;
  const fieldClass =
    "rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[11px] text-zinc-900 disabled:opacity-50 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100";

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label="Speech model"
          value={modelId}
          disabled={busy !== null}
          onChange={(e) => setModelId(e.target.value)}
          className={fieldClass}
        >
          {models.map((m) => (
            <option key={m.spec.id} value={m.spec.id}>
              {m.spec.name}
              {m.installed ? "" : ` · ${formatBytes(m.spec.totalSizeBytes)} download`}
            </option>
          ))}
        </select>
        <select
          aria-label="Spoken language"
          value={language}
          disabled={busy !== null}
          onChange={(e) => setLanguage(e.target.value)}
          className={fieldClass}
        >
          {LANGUAGES.map(([code, name]) => (
            <option key={code} value={code}>
              {name}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-1.5 text-[11px] text-zinc-600 dark:text-zinc-300">
          <input
            type="checkbox"
            checked={translate}
            disabled={busy !== null}
            onChange={(e) => setTranslate(e.target.checked)}
          />
          Translate to English
        </label>
        <div className="ml-auto">
          {busy ? (
            <button
              type="button"
              onClick={handleCancel}
              className="rounded-lg border border-zinc-300 px-3 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
            >
              {busy === "download" ? "Pause" : "Cancel"}
            </button>
          ) : ready ? (
            <button
              type="button"
              disabled={jobs.length === 0}
              onClick={() => void handleTranscribe()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
            >
              <AudioLines className="h-3.5 w-3.5" />
              Transcribe
            </button>
          ) : (
            <button
              type="button"
              disabled={!model}
              onClick={() => void handleDownload()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
            >
              <Download className="h-3.5 w-3.5" />
              {model && model.partialBytes > 0 ? "Resume download" : "Download model"}
            </button>
          )}
        </div>
      </div>

      {busy && (
        <div className="space-y-1">
          <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-800">
            <div
              className="h-full bg-indigo-500 transition-all duration-150"
              style={{ width: `${Math.min(100, Math.max(0, shownPercent))}%` }}
            />
          </div>
          <p className="flex items-center gap-1.5 truncate text-[11px] text-zinc-500">
            <Loader2 className="h-3 w-3 shrink-0 animate-spin" />
            {busy === "download"
              ? `${download?.fileName ?? "Connecting"} · ${shownPercent.toFixed(0)}%`
              : latestText || "Listening for speech..."}
          </p>
        </div>
      )}
      {!busy && jobs.length === 0 && <p className="text-[11px] text-zinc-500">{emptyHint}</p>}
      {message && (
        <p role="status" className="text-[11px] text-amber-600 dark:text-amber-400">
          {message}
        </p>
      )}
    </div>
  );
}
