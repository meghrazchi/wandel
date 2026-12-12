import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  Activity,
  Check,
  Music,
  Pause,
  Play,
  RotateCcw,
  Scissors,
  Volume2,
  X,
} from "lucide-react";
import {
  AudioEqPreset,
  DEFAULT_SETTINGS,
  QueueItem,
  VideoSettings,
  formatDuration,
} from "../types";

interface AudioPreviewModalProps {
  item: QueueItem;
  trimStartSecs: number | null;
  trimEndSecs: number | null;
  audioSettings?: VideoSettings;
  onUpdateAudioSettings?: (patch: Partial<VideoSettings>) => void;
  onApplyTrim: (start: number | null, end: number | null) => void;
  onClose: () => void;
}

export function AudioPreviewModal({
  item,
  trimStartSecs,
  trimEndSecs,
  audioSettings,
  onUpdateAudioSettings,
  onApplyTrim,
  onClose,
}: AudioPreviewModalProps) {
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const ctxRef = useRef<AudioContext | null>(null);
  const gainRef = useRef<GainNode | null>(null);
  const hpRef = useRef<BiquadFilterNode | null>(null);
  const eqRef = useRef<BiquadFilterNode | null>(null);
  const lpRef = useRef<BiquadFilterNode | null>(null);
  const compRef = useRef<DynamicsCompressorNode | null>(null);
  const analyserRef = useRef<AnalyserNode | null>(null);

  const [fx, setFx] = useState<VideoSettings>(
    () => audioSettings ?? DEFAULT_SETTINGS.video
  );
  const [bypassFx, setBypassFx] = useState(false);
  const [duration, setDuration] = useState<number>(item.durationSecs ?? 0);
  const [currentTime, setCurrentTime] = useState<number>(trimStartSecs ?? 0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [start, setStart] = useState<number>(trimStartSecs ?? 0);
  const [end, setEnd] = useState<number>(trimEndSecs ?? item.durationSecs ?? 0);

  const srcUrl = convertFileSrc(item.path);

  const updateFx = (patch: Partial<VideoSettings>) => {
    setFx((prev) => {
      onUpdateAudioSettings?.(patch);
      return { ...prev, ...patch };
    });
  };

  const ensureAudioGraph = () => {
    const el = audioRef.current;
    if (!el || ctxRef.current) return;
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const src = ctx.createMediaElementSource(el);
    const hp = ctx.createBiquadFilter();
    hp.type = "highpass";
    hp.frequency.value = 20;

    const eq = ctx.createBiquadFilter();
    eq.type = "peaking";
    eq.frequency.value = 1000;
    eq.gain.value = 0;

    const lp = ctx.createBiquadFilter();
    lp.type = "lowpass";
    lp.frequency.value = 20000;

    const comp = ctx.createDynamicsCompressor();
    const gain = ctx.createGain();
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 128;

    src.connect(hp);
    hp.connect(eq);
    eq.connect(lp);
    lp.connect(comp);
    comp.connect(gain);
    gain.connect(analyser);
    analyser.connect(ctx.destination);

    ctxRef.current = ctx;
    hpRef.current = hp;
    eqRef.current = eq;
    lpRef.current = lp;
    compRef.current = comp;
    gainRef.current = gain;
    analyserRef.current = analyser;
  };

  // Sync live Web Audio nodes whenever FX settings or Bypass toggle change
  useEffect(() => {
    if (audioRef.current) {
      audioRef.current.playbackRate = bypassFx
        ? 1
        : Math.min(4, Math.max(0.25, fx.speed || 1));
    }
    const hp = hpRef.current;
    const eq = eqRef.current;
    const lp = lpRef.current;
    const comp = compRef.current;
    const gain = gainRef.current;
    if (!hp || !eq || !lp || !comp || !gain) return;

    if (bypassFx) {
      hp.frequency.value = 20;
      eq.type = "peaking";
      eq.gain.value = 0;
      lp.frequency.value = 20000;
      comp.ratio.value = 1;
      gain.gain.value = 1;
      return;
    }

    hp.frequency.value = fx.audioHighpass ? 85 : 20;

    const eqPreset: AudioEqPreset = fx.audioEq ?? "none";
    if (eqPreset === "bass_boost") {
      eq.type = "lowshelf";
      eq.frequency.value = 140;
      eq.gain.value = 7;
    } else if (eqPreset === "treble_boost") {
      eq.type = "highshelf";
      eq.frequency.value = 4200;
      eq.gain.value = 6;
    } else if (eqPreset === "podcast") {
      eq.type = "peaking";
      eq.frequency.value = 2600;
      eq.Q.value = 1.1;
      eq.gain.value = 4.5;
    } else if (eqPreset === "telephone") {
      eq.type = "bandpass";
      eq.frequency.value = 1400;
      eq.Q.value = 1.6;
    } else {
      eq.type = "peaking";
      eq.gain.value = 0;
    }

    lp.frequency.value = fx.audioMuffle ? 900 : 20000;
    comp.threshold.value = fx.audioCompress || fx.audioLimiter ? -20 : 0;
    comp.ratio.value = fx.audioCompress || fx.audioLimiter ? 6 : 1;

    const db = fx.audioGainDb ?? 0;
    gain.gain.value = Math.pow(10, db / 20);
  }, [fx, bypassFx, isPlaying]);

  // Real-time 60fps frequency spectrum bar visualizer
  useEffect(() => {
    let rafId = 0;
    const draw = () => {
      const canvas = canvasRef.current;
      const analyser = analyserRef.current;
      if (canvas) {
        const g = canvas.getContext("2d");
        if (g) {
          const w = canvas.width;
          const h = canvas.height;
          g.clearRect(0, 0, w, h);
          const bars = 48;
          const gap = 2;
          const barW = Math.max(2, (w - gap * (bars - 1)) / bars);
          if (analyser && isPlaying) {
            const bins = new Uint8Array(analyser.frequencyBinCount);
            analyser.getByteFrequencyData(bins);
            for (let i = 0; i < bars; i++) {
              const binIdx = Math.min(bins.length - 1, Math.floor((i / bars) * bins.length));
              const norm = bins[binIdx] / 255;
              const bh = Math.max(3, norm * (h - 6));
              g.fillStyle = bypassFx ? "#71717a" : "#8b5cf6";
              g.fillRect(i * (barW + gap), h - bh, barW, bh);
            }
          } else {
            for (let i = 0; i < bars; i++) {
              g.fillStyle = "#3f3f46";
              g.fillRect(i * (barW + gap), h - 4, barW, 4);
            }
          }
        }
      }
      if (isPlaying) {
        rafId = requestAnimationFrame(draw);
      }
    };
    draw();
    return () => cancelAnimationFrame(rafId);
  }, [isPlaying, bypassFx]);

  useEffect(() => {
    return () => {
      void ctxRef.current?.close();
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const handleLoadedMetadata = () => {
    const a = audioRef.current;
    if (!a || !Number.isFinite(a.duration)) return;
    setDuration(a.duration);
    if (!trimEndSecs || trimEndSecs > a.duration) {
      setEnd(a.duration);
    }
    if (start > 0 && start < a.duration) {
      a.currentTime = start;
    }
  };

  const handleTimeUpdate = () => {
    const a = audioRef.current;
    if (!a) return;
    setCurrentTime(a.currentTime);
    if (end > 0 && a.currentTime >= end) {
      a.pause();
      a.currentTime = start;
      setIsPlaying(false);
    }
  };

  const togglePlay = () => {
    const a = audioRef.current;
    if (!a) return;
    ensureAudioGraph();
    if (ctxRef.current?.state === "suspended") {
      void ctxRef.current.resume();
    }
    if (a.paused) {
      if (a.currentTime < start || a.currentTime >= end) {
        a.currentTime = start;
      }
      void a.play();
      setIsPlaying(true);
    } else {
      a.pause();
      setIsPlaying(false);
    }
  };

  const effectiveEnd = end > 0 ? end : duration;
  const clipLen = Math.max(0, effectiveEnd - start);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-6 backdrop-blur-xs"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-800 dark:bg-zinc-950"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-violet-500/15 text-violet-500">
              <Music className="h-4.5 w-4.5" />
            </div>
            <div className="min-w-0">
              <h3 className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                {item.fileName}
              </h3>
              <p className="text-xs text-zinc-500">
                Range: {start.toFixed(1)}s to {effectiveEnd.toFixed(1)}s ({clipLen.toFixed(1)}s)
              </p>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setBypassFx((v) => !v)}
              className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium cursor-pointer ${
                bypassFx
                  ? "border-amber-500/50 bg-amber-500/15 text-amber-400"
                  : "border-violet-500/40 bg-violet-500/15 text-violet-300"
              }`}
              title="Toggle live Web Audio FX processing vs original dry audio"
            >
              <Activity className="h-3.5 w-3.5" />
              {bypassFx ? "Dry (Bypassed)" : "Live FX On"}
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-zinc-400 transition hover:bg-zinc-100 hover:text-zinc-800 dark:hover:bg-zinc-800 dark:hover:text-zinc-100 cursor-pointer"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <audio
          ref={audioRef}
          src={srcUrl}
          crossOrigin="anonymous"
          onLoadedMetadata={handleLoadedMetadata}
          onTimeUpdate={handleTimeUpdate}
          onEnded={() => setIsPlaying(false)}
        />

        <div className="space-y-4 p-5">
          {/* Live 60fps Spectrum Canvas */}
          <div className="rounded-xl border border-zinc-800 bg-zinc-900/90 p-2.5">
            <canvas
              ref={canvasRef}
              width={480}
              height={64}
              className="h-16 w-full rounded"
            />
          </div>

          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={togglePlay}
              className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-violet-600 text-white shadow-sm transition hover:bg-violet-500 cursor-pointer"
            >
              {isPlaying ? (
                <Pause className="h-4 w-4" />
              ) : (
                <Play className="h-4 w-4 ml-0.5" />
              )}
            </button>
            <div className="flex-1 space-y-2">
              <div className="flex justify-between text-[11px] text-zinc-500">
                <span>Current: {formatDuration(currentTime)}</span>
                <span>Total: {formatDuration(duration)}</span>
              </div>
              <div className="flex items-center gap-2 text-[11px]">
                <span className="w-10 font-semibold text-emerald-500">Start</span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(duration, 0.1)}
                  step={0.1}
                  value={start}
                  onChange={(e) => {
                    const val = Math.min(Number(e.target.value), Math.max(0, effectiveEnd - 0.2));
                    setStart(val);
                    if (audioRef.current) audioRef.current.currentTime = val;
                  }}
                  className="flex-1 accent-emerald-500"
                />
                <span className="w-11 text-right font-mono">{start.toFixed(1)}s</span>
              </div>
              <div className="flex items-center gap-2 text-[11px]">
                <span className="w-10 font-semibold text-amber-500">End</span>
                <input
                  type="range"
                  min={0}
                  max={Math.max(duration, 0.1)}
                  step={0.1}
                  value={effectiveEnd}
                  onChange={(e) => {
                    const val = Math.max(Number(e.target.value), Math.min(duration, start + 0.2));
                    setEnd(val);
                    if (audioRef.current) audioRef.current.currentTime = val;
                  }}
                  className="flex-1 accent-amber-500"
                />
                <span className="w-11 text-right font-mono">{effectiveEnd.toFixed(1)}s</span>
              </div>
            </div>
          </div>

          {/* Live Web Audio FX Rack */}
          <div className="rounded-xl border border-zinc-200 bg-zinc-50 p-3 dark:border-zinc-800 dark:bg-zinc-900/60 space-y-2.5">
            <div className="flex items-center gap-1.5 text-[11px] font-semibold text-violet-400">
              <Volume2 className="h-3.5 w-3.5" />
              Real-Time Audio Mastering Preview
            </div>
            <div className="grid grid-cols-3 gap-3 text-[11px]">
              <label className="flex flex-col gap-1">
                <span className="text-zinc-400">EQ Preset</span>
                <select
                  value={fx.audioEq ?? "none"}
                  onChange={(e) => updateFx({ audioEq: e.target.value as AudioEqPreset })}
                  className="rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-xs text-zinc-100"
                >
                  <option value="none">Flat</option>
                  <option value="podcast">Podcast Voice</option>
                  <option value="bass_boost">Bass Boost</option>
                  <option value="treble_boost">Treble Boost</option>
                  <option value="telephone">Telephone</option>
                </select>
              </label>
              <label className="flex flex-col gap-1">
                <span className="text-zinc-400">Gain ({(fx.audioGainDb ?? 0).toFixed(1)} dB)</span>
                <input
                  type="range"
                  min={-12}
                  max={12}
                  step={0.5}
                  value={fx.audioGainDb ?? 0}
                  onChange={(e) => updateFx({ audioGainDb: Number(e.target.value) })}
                  className="accent-violet-500"
                />
              </label>
              <label className="flex flex-col gap-1">
                <span className="text-zinc-400">Speed ({(fx.speed ?? 1).toFixed(2)}x)</span>
                <input
                  type="range"
                  min={0.5}
                  max={2.0}
                  step={0.05}
                  value={fx.speed ?? 1}
                  onChange={(e) => updateFx({ speed: Number(e.target.value) })}
                  className="accent-violet-500"
                />
              </label>
            </div>
            <div className="flex flex-wrap items-center gap-3 text-[11px] text-zinc-300">
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(fx.audioHighpass)}
                  onChange={(e) => updateFx({ audioHighpass: e.target.checked })}
                />
                80 Hz Rumble Cut
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(fx.audioCompress)}
                  onChange={(e) => updateFx({ audioCompress: e.target.checked })}
                />
                Voice Compressor
              </label>
              <label className="inline-flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={Boolean(fx.audioMuffle)}
                  onChange={(e) => updateFx({ audioMuffle: e.target.checked })}
                />
                Muffle / Underwater
              </label>
            </div>
          </div>

          <div className="flex items-center justify-between border-t border-zinc-200 pt-3 dark:border-zinc-800">
            <button
              type="button"
              onClick={() => {
                setStart(0);
                setEnd(duration);
                onApplyTrim(null, null);
              }}
              className="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800 cursor-pointer"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              Reset
            </button>
            <button
              type="button"
              onClick={() => {
                const s = start > 0.05 ? Number(start.toFixed(2)) : null;
                const e =
                  duration > 0 && effectiveEnd < duration - 0.05
                    ? Number(effectiveEnd.toFixed(2))
                    : null;
                onApplyTrim(s, e);
                onClose();
              }}
              className="inline-flex items-center gap-1.5 rounded-xl bg-violet-600 px-4 py-2 text-xs font-semibold text-white hover:bg-violet-500 cursor-pointer"
            >
              <Scissors className="h-3.5 w-3.5" />
              <Check className="h-3.5 w-3.5" />
              Apply Trim
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
