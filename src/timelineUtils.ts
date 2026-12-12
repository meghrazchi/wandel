import { TimelineClip, TimelineTransition } from "./types";

export interface TimelineClipLayout {
  index: number;
  startSecs: number;
  durationSecs: number;
  endSecs: number;
}

export function effectiveClipDuration(c: TimelineClip): number {
  if (c.kind === "image" || c.kind === "title_card") {
    return Math.max(0.5, c.durationSecs || 3.5);
  }
  const src = c.sourceDurationSecs || c.durationSecs || 5;
  const end = c.outSecs > c.inSecs + 0.05 ? Math.min(c.outSecs, src) : src;
  const raw = Math.max(0.1, end - Math.max(0, c.inSecs));
  return raw / Math.max(0.25, c.speed || 1);
}

export function computeTimelineLayout(
  clips: TimelineClip[],
  transitions: TimelineTransition[]
): { items: TimelineClipLayout[]; totalSecs: number } {
  const items: TimelineClipLayout[] = [];
  let cursor = 0;
  for (let i = 0; i < clips.length; i++) {
    const dur = effectiveClipDuration(clips[i]);
    const startSecs = cursor;
    const endSecs = startSecs + dur;
    items.push({ index: i, startSecs, durationSecs: dur, endSecs });
    const tr = i < transitions.length ? transitions[i] : null;
    const overlap =
      tr && tr.kind !== "none" ? Math.min(tr.durationSecs, dur * 0.45) : 0;
    cursor = i < clips.length - 1 ? Math.max(startSecs + 0.1, endSecs - overlap) : endSecs;
  }
  return { items, totalSecs: items.length > 0 ? items[items.length - 1].endSecs : 0 };
}

export function locateTimelinePosition(
  items: TimelineClipLayout[],
  timeSecs: number
): { clipIndex: number; localSecs: number } {
  if (items.length === 0) return { clipIndex: 0, localSecs: 0 };
  const t = Math.max(0, timeSecs);
  for (let i = items.length - 1; i >= 0; i--) {
    if (t >= items[i].startSecs) {
      const local = Math.min(items[i].durationSecs, t - items[i].startSecs);
      return { clipIndex: i, localSecs: local };
    }
  }
  return { clipIndex: 0, localSecs: 0 };
}

export function timeToPx(secs: number, pxPerSec: number): number {
  return Math.max(0, secs) * Math.max(10, pxPerSec);
}

export function pxToTime(px: number, pxPerSec: number): number {
  return Math.max(0, px) / Math.max(10, pxPerSec);
}

export function chooseRulerStep(pxPerSec: number): { majorSecs: number; minorSecs: number } {
  if (pxPerSec >= 80) return { majorSecs: 1, minorSecs: 0.25 };
  if (pxPerSec >= 45) return { majorSecs: 2, minorSecs: 0.5 };
  if (pxPerSec >= 24) return { majorSecs: 5, minorSecs: 1 };
  return { majorSecs: 10, minorSecs: 2 };
}

export function formatTimecode(secs: number): string {
  const clamped = Math.max(0, Number.isFinite(secs) ? secs : 0);
  const mins = Math.floor(clamped / 60);
  const rem = clamped - mins * 60;
  const whole = Math.floor(rem);
  const hundredths = Math.floor((rem - whole) * 100);
  return `${String(mins).padStart(2, "0")}:${String(whole).padStart(2, "0")}.${String(
    hundredths
  ).padStart(2, "0")}`;
}

/**
 * Snaps `targetSecs` to the nearest anchor in `anchors` within `thresholdSecs` when `enabled` is true.
 */
export function snapTimelineTime(
  targetSecs: number,
  anchors: number[],
  thresholdSecs: number,
  enabled: boolean
): number {
  const clamped = Math.max(0, targetSecs);
  if (!enabled || thresholdSecs <= 0 || anchors.length === 0) return clamped;
  let best = clamped;
  let bestDist = thresholdSecs;
  for (const a of anchors) {
    const dist = Math.abs(clamped - a);
    if (dist <= bestDist) {
      bestDist = dist;
      best = a;
    }
  }
  return Math.max(0, best);
}

/**
 * Computes effective live monitor audio gain (0..1) for a Track A1 audio clip at `localTrackSecs`,
 * applying fade-in, fade-out, and optional ducking when the main video clip has unmuted audio.
 */
export function computeAudioTrackLiveGain(
  baseVolume: number,
  localTrackSecs: number,
  trackDurationSecs: number,
  fadeInSecs: number,
  fadeOutSecs: number,
  duckUnderVideo: boolean,
  mainVideoHasActiveAudio: boolean
): number {
  let gain = Math.max(0, Math.min(1, baseVolume));
  if (fadeInSecs > 0.01 && localTrackSecs < fadeInSecs) {
    gain *= Math.max(0, localTrackSecs / fadeInSecs);
  }
  if (fadeOutSecs > 0.01 && trackDurationSecs > fadeOutSecs) {
    const rem = trackDurationSecs - localTrackSecs;
    if (rem < fadeOutSecs) {
      gain *= Math.max(0, rem / fadeOutSecs);
    }
  }
  if (duckUnderVideo && mainVideoHasActiveAudio) {
    gain *= 0.3;
  }
  return Math.max(0, Math.min(1, gain));
}
