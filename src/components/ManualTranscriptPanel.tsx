import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { Flag, Pause, Play, Plus, RotateCcw, RotateCw } from "lucide-react";
import { SubtitleCue } from "../types";
import { createManualCue, formatTimecode } from "../timelineUtils";

const SPEEDS = [0.5, 0.75, 1, 1.25];
const AUDIO_EXTENSIONS = /\.(mp3|wav|m4a|aac|flac|ogg|opus)$/i;

interface ManualTranscriptPanelProps {
  mediaPath: string | null;
  cues: SubtitleCue[];
  onAddCue: (cue: SubtitleCue) => void;
  onClear: () => void;
}

/** Play the media, type what you hear, and each line becomes a timed cue. */
export function ManualTranscriptPanel({
  mediaPath,
  cues,
  onAddCue,
  onClear,
}: ManualTranscriptPanelProps) {
  const mediaRef = useRef<HTMLVideoElement & HTMLAudioElement>(null);
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [speed, setSpeed] = useState(1);
  const [markedStart, setMarkedStart] = useState<number | null>(null);
  const [line, setLine] = useState("");

  useEffect(() => {
    if (mediaRef.current) mediaRef.current.playbackRate = speed;
  }, [speed, ready]);

  /** Exact position, because `timeupdate` only fires a few times per second. */
  const playhead = () => (ready && mediaRef.current ? mediaRef.current.currentTime : null);

  const seekBy = (delta: number) => {
    const media = mediaRef.current;
    if (media) media.currentTime = Math.max(0, media.currentTime + delta);
  };

  const togglePlay = () => {
    const media = mediaRef.current;
    if (!media) return;
    if (media.paused) void media.play().catch(() => setFailed(true));
    else media.pause();
  };

  const addLine = () => {
    const cue = createManualCue(cues, line, markedStart, playhead());
    if (!cue) return;
    onAddCue(cue);
    setLine("");
    setMarkedStart(cue.endSecs);
  };

  const mediaProps = {
    ref: mediaRef,
    controls: true,
    preload: "metadata",
    onLoadedMetadata: () => setReady(true),
    onError: () => {
      setReady(false);
      setFailed(true);
    },
    onPlay: () => setPlaying(true),
    onPause: () => setPlaying(false),
    onTimeUpdate: () => setTime(mediaRef.current?.currentTime ?? 0),
    onSeeked: () => setTime(mediaRef.current?.currentTime ?? 0),
  };
  const buttonClass =
    "inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2 py-1 text-[11px] text-zinc-700 hover:bg-zinc-100 disabled:opacity-40 dark:border-zinc-700 dark:text-zinc-200 dark:hover:bg-zinc-800 cursor-pointer";

  return (
    <div className="space-y-2">
      {!mediaPath ? (
        <p className="text-[11px] text-zinc-500">
          Choose a video or audio file to play while you type. Without one, lines are timed by
          their length.
        </p>
      ) : failed ? (
        <p role="status" className="text-[11px] text-amber-600 dark:text-amber-400">
          This file cannot be played here. Convert it to MP4 or MP3 first, or add lines without
          playback.
        </p>
      ) : (
        <>
          {AUDIO_EXTENSIONS.test(mediaPath) ? (
            <audio {...mediaProps} src={convertFileSrc(mediaPath)} className="w-full" />
          ) : (
            <video
              {...mediaProps}
              playsInline
              src={convertFileSrc(mediaPath)}
              className="max-h-56 w-full rounded-lg bg-black"
            />
          )}
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" disabled={!ready} onClick={() => seekBy(-3)} className={buttonClass}>
              <RotateCcw className="h-3 w-3" />
              3s
            </button>
            <button
              type="button"
              disabled={!ready}
              onClick={togglePlay}
              className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
            >
              {playing ? <Pause className="h-3 w-3" /> : <Play className="h-3 w-3" />}
              {playing ? "Pause" : "Play"}
            </button>
            <button type="button" disabled={!ready} onClick={() => seekBy(3)} className={buttonClass}>
              <RotateCw className="h-3 w-3" />
              3s
            </button>
            <select
              aria-label="Playback speed"
              value={speed}
              onChange={(e) => setSpeed(Number(e.target.value))}
              className="rounded-lg border border-zinc-200 bg-white px-2 py-1 text-[11px] text-zinc-900 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100"
            >
              {SPEEDS.map((s) => (
                <option key={s} value={s}>
                  {s}x
                </option>
              ))}
            </select>
            <button
              type="button"
              disabled={!ready}
              onClick={() => setMarkedStart(playhead())}
              title="Start the next line at the current position"
              className={buttonClass}
            >
              <Flag className="h-3 w-3" />
              Mark start
            </button>
            {ready && (
              <span className="text-[11px] tabular-nums text-zinc-600 dark:text-zinc-300">
                Line starts at {formatTimecode(markedStart ?? time)}
              </span>
            )}
          </div>
        </>
      )}

      <div className="flex items-end gap-2">
        <textarea
          rows={2}
          value={line}
          aria-label="Transcript line"
          placeholder="Type what you hear, then press Enter..."
          onChange={(e) => setLine(e.target.value)}
          onKeyDown={(e) => {
            // Enter also confirms a composition in Chinese, Japanese and Korean input.
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              addLine();
            }
          }}
          className="flex-1 resize-none rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-xs text-zinc-900 focus:border-indigo-500 focus:outline-none dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100"
        />
        <div className="flex flex-col gap-1">
          <button
            type="button"
            disabled={!line.trim()}
            onClick={addLine}
            className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-3 py-1 text-[11px] font-medium text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
          >
            <Plus className="h-3 w-3" />
            Add line
          </button>
          <button
            type="button"
            disabled={cues.length === 0}
            onClick={() => {
              onClear();
              setMarkedStart(null);
            }}
            className={buttonClass}
          >
            Clear all
          </button>
        </div>
      </div>
    </div>
  );
}
