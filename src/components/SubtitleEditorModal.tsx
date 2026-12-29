import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { AudioLines, Captions, Copy, FileText, Plus, Save, Trash2, X } from "lucide-react";
import { SubtitleCue } from "../types";
import { formatTranscript } from "../timelineUtils";
import { AutoTranscriptPanel, TranscriptJob } from "./AutoTranscriptPanel";
import { ManualTranscriptPanel } from "./ManualTranscriptPanel";

export type TranscriptMode = "auto" | "manual";

/** Example cues of a new file. Compared by identity, so a transcript never mixes with them. */
const PLACEHOLDER_CUES: SubtitleCue[] = [
  { startSecs: 0.2, endSecs: 2.5, text: "First caption line" },
  { startSecs: 2.7, endSecs: 5.0, text: "Second caption line" },
];

interface SubtitleEditorModalProps {
  subtitlePath: string | null;
  offsetSecs?: number;
  /** Video or audio file offered for the transcript. */
  mediaPath?: string | null;
  /** Open directly on this transcript mode with no placeholder cues. */
  startWithTranscript?: TranscriptMode | null;
  onSaved: (savedPath: string, cueCount: number) => void;
  onClose: () => void;
}

export function SubtitleEditorModal({
  subtitlePath,
  offsetSecs = 0,
  mediaPath = null,
  startWithTranscript = null,
  onSaved,
  onClose,
}: SubtitleEditorModalProps) {
  const [cues, setCues] = useState<SubtitleCue[]>([]);
  const [loading, setLoading] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [showScriptGen, setShowScriptGen] = useState(false);
  const [scriptText, setScriptText] = useState("");
  const [scriptDuration, setScriptDuration] = useState(15);
  const [showTranscript, setShowTranscript] = useState(startWithTranscript !== null);
  const [transcriptMode, setTranscriptMode] = useState<TranscriptMode>(startWithTranscript ?? "auto");
  const [transcriptMedia, setTranscriptMedia] = useState<string | null>(mediaPath);
  const [timestamps, setTimestamps] = useState(false);
  const transcriptJobs = useMemo<TranscriptJob[]>(
    () => (transcriptMedia ? [{ path: transcriptMedia }] : []),
    [transcriptMedia]
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    if (!subtitlePath) {
      if (startWithTranscript) return;
      setCues(PLACEHOLDER_CUES);
      return;
    }
    let cancelled = false;
    setLoading(true);
    invoke<SubtitleCue[]>("parse_subtitles_preview", {
      path: subtitlePath,
      offsetSecs,
    })
      .then((parsed) => {
        if (!cancelled) {
          setCues(
            parsed.length > 0
              ? parsed
              : [{ startSecs: 0.2, endSecs: 2.5, text: "New caption" }]
          );
        }
      })
      .catch((err) => {
        if (!cancelled) setStatus(`Failed to load subtitles: ${String(err)}`);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [subtitlePath, offsetSecs, startWithTranscript]);

  const updateCue = (idx: number, patch: Partial<SubtitleCue>) => {
    setCues((prev) =>
      prev.map((c, i) => (i === idx ? { ...c, ...patch } : c))
    );
  };

  const addCue = () => {
    setCues((prev) => {
      const lastEnd = prev.length > 0 ? prev[prev.length - 1].endSecs : 0;
      const start = Math.round((lastEnd + 0.2) * 100) / 100;
      return [...prev, { startSecs: start, endSecs: start + 2.0, text: "" }];
    });
  };

  const removeCue = (idx: number) => {
    setCues((prev) => prev.filter((_, i) => i !== idx));
  };

  const shiftAll = (delta: number) => {
    setCues((prev) =>
      prev.map((c) => {
        const startSecs = Math.max(0, Math.round((c.startSecs + delta) * 100) / 100);
        const endSecs = Math.max(
          startSecs + 0.1,
          Math.round((c.endSecs + delta) * 100) / 100
        );
        return { ...c, startSecs, endSecs };
      })
    );
  };

  const handleAutoWrap = async () => {
    try {
      const wrapped = await invoke<SubtitleCue[]>("wrap_subtitles_cues", {
        cues,
        maxChars: 32,
      });
      setCues(wrapped);
      setStatus("Wrapped all cues to 32 chars/line for Reels & TikTok.");
    } catch (err) {
      setStatus(`Wrap failed: ${String(err)}`);
    }
  };

  const handleGenerateFromScript = async () => {
    if (!scriptText.trim()) {
      setStatus("Paste a voiceover script first.");
      return;
    }
    try {
      const generated = await invoke<SubtitleCue[]>(
        "generate_subtitles_from_script",
        {
          script: scriptText,
          durationSecs: Math.max(1, scriptDuration),
          maxChars: 32,
        }
      );
      if (generated.length > 0) {
        setCues(generated);
        setShowScriptGen(false);
        setStatus(`Generated ${generated.length} timed cues.`);
      }
    } catch (err) {
      setStatus(`Script generation failed: ${String(err)}`);
    }
  };

  const handlePickMedia = async () => {
    const selected = await open({
      multiple: false,
      title: "Select a video or audio file to transcribe",
      filters: [
        {
          name: "Video & Audio",
          extensions: [
            "mp4", "mov", "mkv", "webm", "avi", "m4v",
            "mp3", "wav", "m4a", "aac", "flac", "ogg", "opus",
          ],
        },
      ],
    });
    if (typeof selected === "string") setTranscriptMedia(selected);
  };

  const handleCopyText = async () => {
    try {
      await navigator.clipboard.writeText(formatTranscript(cues, timestamps));
      setStatus("Copied transcript text.");
    } catch (err) {
      setStatus(`Copy failed: ${String(err)}`);
    }
  };

  const handleSaveText = async () => {
    const stem = transcriptMedia?.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "transcript";
    try {
      const chosen = await save({
        title: "Save Transcript (.txt)",
        defaultPath: `${stem}.txt`,
        filters: [{ name: "Plain Text (.txt)", extensions: ["txt"] }],
      });
      if (!chosen) return;
      await invoke("save_transcript_file", {
        cues: cues.filter((c) => c.text.trim()),
        outputPath: chosen,
        timestamps,
      });
      setStatus("Saved transcript text.");
    } catch (err) {
      setStatus(`Save failed: ${String(err)}`);
    }
  };

  const handleSave = async (saveAs: boolean) => {
    const cleaned = cues
      .filter((c) => c.text.trim().length > 0)
      .sort((a, b) => a.startSecs - b.startSecs);
    if (cleaned.length === 0) {
      setStatus("Add at least one non-empty caption before saving.");
      return;
    }

    let dest = saveAs ? null : subtitlePath;
    if (!dest) {
      const defaultName = subtitlePath
        ? subtitlePath.split(/[\\/]/).pop() ?? "captions.srt"
        : "captions.srt";
      const chosen = await save({
        title: "Save Subtitles (.srt or .vtt)",
        defaultPath: defaultName,
        filters: [
          { name: "SubRip Subtitles (.srt)", extensions: ["srt"] },
          { name: "WebVTT Subtitles (.vtt)", extensions: ["vtt"] },
        ],
      });
      if (!chosen) return;
      dest = chosen;
    }

    try {
      const count = await invoke<number>("save_subtitles_file", {
        cues: cleaned,
        outputPath: dest,
      });
      onSaved(dest, count);
      onClose();
    } catch (err) {
      setStatus(`Save failed: ${String(err)}`);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-6 backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="flex max-h-[88vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-800 dark:bg-zinc-950"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-3.5 dark:border-zinc-800">
          <div className="flex items-center gap-2 min-w-0">
            <Captions className="h-4 w-4 text-indigo-500 shrink-0" />
            <div className="min-w-0">
              <h3 className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                Subtitle Quick-Editor
              </h3>
              <p className="truncate text-[11px] text-zinc-500">
                {subtitlePath ? subtitlePath.split(/[\\/]/).pop() : "New .srt / .vtt file"} ({cues.length} cues)
              </p>
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              aria-pressed={showTranscript}
              onClick={() => setShowTranscript((v) => !v)}
              className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-2 py-1 text-[11px] font-medium text-indigo-600 hover:bg-indigo-500/20 dark:text-indigo-300 cursor-pointer"
            >
              <AudioLines className="h-3.5 w-3.5" />
              Transcript
            </button>
            <button
              type="button"
              onClick={() => setShowScriptGen((v) => !v)}
              className="rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-2 py-1 text-[11px] font-medium text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300 cursor-pointer"
            >
              From Script
            </button>
            <button
              type="button"
              onClick={handleAutoWrap}
              title="Auto-wrap all lines to 32 characters for portrait 9:16 mobile screens"
              className="rounded-lg border border-zinc-200 px-2 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
            >
              Wrap 32ch
            </button>
            <button
              type="button"
              onClick={() => shiftAll(-0.5)}
              className="rounded-lg border border-zinc-200 px-2 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
            >
              -0.5s All
            </button>
            <button
              type="button"
              onClick={() => shiftAll(0.5)}
              className="rounded-lg border border-zinc-200 px-2 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
            >
              +0.5s All
            </button>
            <button
              type="button"
              onClick={addCue}
              className="inline-flex items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-2.5 py-1 text-[11px] font-medium text-indigo-600 hover:bg-indigo-500/20 dark:text-indigo-300 cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5" />
              Add Cue
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-100 cursor-pointer"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-2">
          {showTranscript && (
            <div className="mb-3 space-y-2 rounded-xl border border-indigo-500/40 bg-indigo-500/5 p-3">
              <div className="flex items-center justify-between gap-2">
                <span className="min-w-0 truncate text-xs font-semibold text-indigo-700 dark:text-indigo-300">
                  {transcriptMedia
                    ? transcriptMedia.split(/[\\/]/).pop()
                    : "Transcript (offline)"}
                </span>
                <div className="ml-auto flex shrink-0 rounded-lg border border-zinc-200 p-0.5 dark:border-zinc-700">
                  {(["auto", "manual"] as const).map((mode) => (
                    <button
                      key={mode}
                      type="button"
                      aria-pressed={transcriptMode === mode}
                      onClick={() => setTranscriptMode(mode)}
                      className={`rounded-md px-2 py-0.5 text-[11px] font-medium cursor-pointer ${
                        transcriptMode === mode
                          ? "bg-indigo-600 text-white"
                          : "text-zinc-600 hover:bg-zinc-100 dark:text-zinc-300 dark:hover:bg-zinc-800"
                      }`}
                    >
                      {mode === "auto" ? "Auto" : "Manual"}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={() => void handlePickMedia()}
                  className="shrink-0 rounded-lg border border-zinc-200 px-2 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
                >
                  Choose file
                </button>
              </div>
              {transcriptMode === "auto" ? (
                <AutoTranscriptPanel
                  key={transcriptMedia ?? "none"}
                  jobs={transcriptJobs}
                  emptyHint="Choose a video or audio file. Speech is recognized on this computer."
                  onTranscribed={([result]) => {
                    setCues(result);
                    setStatus(`Transcribed ${result.length} cues. Review them, then save.`);
                  }}
                />
              ) : (
                <ManualTranscriptPanel
                  key={transcriptMedia ?? "none"}
                  mediaPath={transcriptMedia}
                  cues={cues === PLACEHOLDER_CUES ? [] : cues}
                  onAddCue={(cue) => {
                    setCues((prev) =>
                      [...(prev === PLACEHOLDER_CUES ? [] : prev), cue].sort(
                        (a, b) => a.startSecs - b.startSecs
                      )
                    );
                    setStatus(null);
                  }}
                  onClear={() => setCues([])}
                />
              )}
              {cues.some((c) => c.text.trim()) && (
                <div className="flex flex-wrap items-center gap-2 border-t border-indigo-500/20 pt-2">
                  <button
                    type="button"
                    onClick={() => void handleCopyText()}
                    className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2 py-1 text-[11px] text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
                  >
                    <Copy className="h-3 w-3" />
                    Copy text
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleSaveText()}
                    className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2 py-1 text-[11px] text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
                  >
                    <FileText className="h-3 w-3" />
                    Save .txt
                  </button>
                  <label className="flex items-center gap-1.5 text-[11px] text-zinc-600 dark:text-zinc-300">
                    <input
                      type="checkbox"
                      checked={timestamps}
                      onChange={(e) => setTimestamps(e.target.checked)}
                    />
                    Timestamps
                  </label>
                </div>
              )}
            </div>
          )}
          {showScriptGen && (
            <div className="mb-3 space-y-2 rounded-xl border border-emerald-500/40 bg-emerald-500/5 p-3">
              <div className="flex items-center justify-between">
                <span className="text-xs font-semibold text-emerald-700 dark:text-emerald-300">
                  Generate Timed Cues from Plain-Text Script
                </span>
                <label className="flex items-center gap-1.5 text-[11px] text-zinc-600 dark:text-zinc-300">
                  <span>Clip Duration (s)</span>
                  <input
                    type="number"
                    min={1}
                    max={600}
                    step={1}
                    value={scriptDuration}
                    onChange={(e) => setScriptDuration(Math.max(1, Number(e.target.value) || 15))}
                    className="w-16 rounded border border-zinc-200 bg-white px-1.5 py-0.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
                  />
                </label>
              </div>
              <textarea
                rows={3}
                value={scriptText}
                onChange={(e) => setScriptText(e.target.value)}
                placeholder="Paste your voiceover script here. Wandel will split it into 9:16 mobile-friendly cues weighted across the clip duration..."
                className="w-full resize-none rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs text-zinc-900 focus:border-emerald-500 focus:outline-none dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100"
              />
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setShowScriptGen(false)}
                  className="rounded-lg border border-zinc-200 px-2.5 py-1 text-[11px] text-zinc-600 dark:border-zinc-700 dark:text-zinc-300 cursor-pointer"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  onClick={handleGenerateFromScript}
                  className="rounded-lg bg-emerald-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-emerald-500 cursor-pointer"
                >
                  Generate Timed Cues
                </button>
              </div>
            </div>
          )}
          {loading ? (
            <p className="py-12 text-center text-xs text-zinc-500">Loading cues...</p>
          ) : (
            cues.map((cue, idx) => (
              <div
                key={idx}
                className="flex items-start gap-2 rounded-xl border border-zinc-200 bg-zinc-50/70 p-2.5 dark:border-zinc-800 dark:bg-zinc-900/60"
              >
                <span className="mt-1.5 w-6 text-center text-[10px] font-semibold text-zinc-400">
                  #{idx + 1}
                </span>
                <div className="flex flex-col gap-1 w-28 shrink-0">
                  <label className="flex items-center justify-between text-[10px] text-zinc-500">
                    <span>In (s)</span>
                    <input
                      type="number"
                      step={0.1}
                      min={0}
                      value={cue.startSecs}
                      onChange={(e) =>
                        updateCue(idx, { startSecs: Math.max(0, Number(e.target.value) || 0) })
                      }
                      className="w-16 rounded border border-zinc-200 bg-white px-1.5 py-0.5 text-[11px] dark:border-zinc-700 dark:bg-zinc-950"
                    />
                  </label>
                  <label className="flex items-center justify-between text-[10px] text-zinc-500">
                    <span>Out (s)</span>
                    <input
                      type="number"
                      step={0.1}
                      min={0.1}
                      value={cue.endSecs}
                      onChange={(e) =>
                        updateCue(idx, { endSecs: Math.max(0.1, Number(e.target.value) || 0.1) })
                      }
                      className="w-16 rounded border border-zinc-200 bg-white px-1.5 py-0.5 text-[11px] dark:border-zinc-700 dark:bg-zinc-950"
                    />
                  </label>
                </div>
                <textarea
                  rows={2}
                  value={cue.text}
                  placeholder="Caption text..."
                  onChange={(e) => updateCue(idx, { text: e.target.value })}
                  className="flex-1 resize-none rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs text-zinc-900 focus:border-indigo-500 focus:outline-none dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100"
                />
                <button
                  type="button"
                  onClick={() => removeCue(idx)}
                  title="Delete cue"
                  className="mt-1 rounded-lg p-1.5 text-zinc-400 hover:bg-red-500/10 hover:text-red-500 cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))
          )}
        </div>

        <div className="flex items-center justify-between border-t border-zinc-200 px-5 py-3 dark:border-zinc-800">
          <span
            className={`text-xs ${
              status?.toLowerCase().includes("failed")
                ? "text-rose-500"
                : "text-zinc-600 dark:text-zinc-300"
            }`}
          >
            {status ?? ""}
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => handleSave(true)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer"
            >
              <Save className="h-3.5 w-3.5" />
              Save As (.srt / .vtt)
            </button>
            {subtitlePath && (
              <button
                type="button"
                onClick={() => handleSave(false)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 cursor-pointer"
              >
                <Save className="h-3.5 w-3.5" />
                Overwrite File
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
