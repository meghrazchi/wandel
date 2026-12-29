import {
  SubtitleCue,
  TimelineAudioTrack,
  TimelineClip,
  TimelineOverlay,
  TimelineTransition,
} from "./types";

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
  const safeSecs = Number.isFinite(secs) ? Math.max(0, secs) : 0;
  const safePps = Number.isFinite(pxPerSec) ? Math.max(10, pxPerSec) : 50;
  return safeSecs * safePps;
}

export function pxToTime(px: number, pxPerSec: number): number {
  const safePx = Number.isFinite(px) ? Math.max(0, px) : 0;
  const safePps = Number.isFinite(pxPerSec) ? Math.max(10, pxPerSec) : 50;
  return safePx / safePps;
}

export function chooseRulerStep(pxPerSec: number): { majorSecs: number; minorSecs: number } {
  if (pxPerSec >= 140) return { majorSecs: 0.5, minorSecs: 0.1 };
  if (pxPerSec >= 80) return { majorSecs: 1, minorSecs: 0.25 };
  if (pxPerSec >= 45) return { majorSecs: 2, minorSecs: 0.5 };
  if (pxPerSec >= 24) return { majorSecs: 5, minorSecs: 1 };
  return { majorSecs: 10, minorSecs: 2 };
}

/**
 * Computes the new `scrollLeft` when zooming `pxPerSec` so the exact timeline timestamp
 * under the mouse pointer (`cursorOffsetX` relative to scroll viewport) remains anchored.
 */
export function computeZoomScrollLeft(
  oldPxPerSec: number,
  newPxPerSec: number,
  currentScrollLeft: number,
  cursorOffsetX: number,
  trackHeaderWidth: number
): number {
  const safeOld = Math.max(10, Number.isFinite(oldPxPerSec) ? oldPxPerSec : 50);
  const safeNew = Math.max(10, Number.isFinite(newPxPerSec) ? newPxPerSec : 50);
  const safeScroll = Math.max(0, Number.isFinite(currentScrollLeft) ? currentScrollLeft : 0);
  const cursorInTrack = Math.max(0, cursorOffsetX - trackHeaderWidth);
  const timeUnderCursor = (safeScroll + cursorInTrack) / safeOld;
  return Math.max(0, timeUnderCursor * safeNew - cursorInTrack);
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

export function effectiveAudioDuration(at: TimelineAudioTrack): number {
  const end =
    at.trimOutSecs > at.trimInSecs + 0.05
      ? at.trimOutSecs
      : at.sourceDurationSecs ?? 10;
  return Math.max(0.2, end - Math.max(0, at.trimInSecs));
}

/**
 * Packs audio tracks into stacked lanes (A1, A2, A3...) so overlapping audio tracks
 * playing simultaneously remain clearly visible and independently editable.
 */
export function assignAudioLanes(tracks: TimelineAudioTrack[]): {
  laneCount: number;
  lanes: Record<string, number>;
} {
  const laneEnds: number[] = [];
  const lanes: Record<string, number> = {};
  const sorted = [...tracks].sort((a, b) => a.startAtSecs - b.startAtSecs);
  for (const t of sorted) {
    const start = Math.max(0, t.startAtSecs);
    const end = start + effectiveAudioDuration(t);
    let placed = -1;
    for (let i = 0; i < laneEnds.length; i++) {
      if (laneEnds[i] <= start + 0.02) {
        placed = i;
        laneEnds[i] = end;
        break;
      }
    }
    if (placed === -1) {
      placed = laneEnds.length;
      laneEnds.push(end);
    }
    lanes[t.id] = placed;
  }
  return { laneCount: Math.max(1, laneEnds.length), lanes };
}

/**
 * Computes clamped source media timestamp for a video clip at a given local timeline offset.
 */
export function computeMediaTimeForClip(clip: TimelineClip, localSecs: number): number {
  const startT = Math.max(0, clip.inSecs || 0);
  const src = clip.sourceDurationSecs || clip.durationSecs || 5;
  const endT = clip.outSecs > startT + 0.05 ? Math.min(clip.outSecs, src) : src;
  const raw = startT + Math.max(0, localSecs) * Math.max(0.25, clip.speed || 1);
  return Math.max(startT, Math.min(endT, raw));
}

/**
 * Computes a trim patch for a clip's start or end edge at `localSecs` inside the clip.
 * Returns null if the trim point would leave less than 0.2s of clip duration.
 */
export function trimClipRangeAtLocalTime(
  clip: TimelineClip,
  localSecs: number,
  edge: "start" | "end"
): Partial<TimelineClip> | null {
  if (clip.kind !== "video") {
    if (edge === "end") {
      const nextDur = Number(Math.max(0.5, Math.min(30, localSecs)).toFixed(2));
      return { durationSecs: nextDur };
    }
    const rem = (clip.durationSecs || 3.5) - localSecs;
    if (rem < 0.5) return null;
    return { durationSecs: Number(rem.toFixed(2)) };
  }
  const startT = Math.max(0, clip.inSecs || 0);
  const src = clip.sourceDurationSecs || clip.durationSecs || 5;
  const endT = clip.outSecs > startT + 0.05 ? Math.min(clip.outSecs, src) : src;
  const mediaT = computeMediaTimeForClip(clip, localSecs);
  if (edge === "start") {
    if (mediaT >= endT - 0.2) return null;
    return { inSecs: Number(mediaT.toFixed(2)) };
  }
  if (mediaT <= startT + 0.2) return null;
  return { outSecs: Number(mediaT.toFixed(2)) };
}

export const VOICE_EQ_BANDS = [
  { freq: 80, label: "80 Hz", role: "Bass" },
  { freq: 250, label: "250 Hz", role: "Warmth" },
  { freq: 1000, label: "1 kHz", role: "Voice" },
  { freq: 4000, label: "4 kHz", role: "Clarity" },
  { freq: 12000, label: "12 kHz", role: "Air" },
] as const;

export const VOICE_EQ_PRESETS: {
  id: string;
  label: string;
  bands: [number, number, number, number, number];
}[] = [
  { id: "flat", label: "Flat", bands: [0, 0, 0, 0, 0] },
  { id: "voice", label: "Voice Clarity", bands: [-3, -1, 2, 5, 3] },
  { id: "podcast", label: "Podcast", bands: [-4, 2, 3, 4, 2] },
  { id: "warm", label: "Warm", bands: [3, 4, 1, -1, -2] },
  { id: "bass", label: "Bass Boost", bands: [6, 3, 0, 0, 1] },
  { id: "broadcast", label: "Broadcast", bands: [-2, 1, 4, 5, 4] },
];

/**
 * Computes the total playable project duration across both the Video Line (V1) and Audio Line (A1..An).
 */
export function computeProjectTotalDuration(
  videoTotalSecs: number,
  audioTracks: TimelineAudioTrack[]
): number {
  let maxEnd = Math.max(0, videoTotalSecs);
  for (const at of audioTracks) {
    const end = Math.max(0, at.startAtSecs) + effectiveAudioDuration(at);
    if (end > maxEnd) maxEnd = end;
  }
  return maxEnd;
}

/**
 * Reorders a clip from `fromIdx` to `toIdx` on Track V1 while preserving transitions length.
 */
export function reorderClipsWithTransitions(
  clips: TimelineClip[],
  transitions: TimelineTransition[],
  fromIdx: number,
  toIdx: number
): { clips: TimelineClip[]; transitions: TimelineTransition[] } {
  if (
    fromIdx === toIdx ||
    fromIdx < 0 ||
    toIdx < 0 ||
    fromIdx >= clips.length ||
    toIdx >= clips.length
  ) {
    return { clips, transitions };
  }
  const nextClips = [...clips];
  const [moved] = nextClips.splice(fromIdx, 1);
  nextClips.splice(toIdx, 0, moved);
  const needed = Math.max(0, nextClips.length - 1);
  const nextTrans = [...transitions];
  while (nextTrans.length < needed) {
    nextTrans.push({ kind: "dissolve", durationSecs: 0.75 });
  }
  return { clips: nextClips, transitions: nextTrans.slice(0, needed) };
}

/**
 * Resolves the explicit audio lane for a track (0 = Dedicated Extracted Audio A1,
 * 1+ = Music/Voiceover/SFX A2, A3...). Falls back to 0 for linked extracted audio and 1 otherwise.
 */
export function resolveAudioTrackLane(track: TimelineAudioTrack): number {
  if (typeof track.laneIndex === "number" && Number.isFinite(track.laneIndex) && track.laneIndex >= 0) {
    return Math.floor(track.laneIndex);
  }
  return track.linkedClipId ? 0 : 1;
}

/**
 * Computes total visible audio lanes (minimum 2: A1 Extracted + A2 Audio, plus any user-added lanes).
 */
export function computeExplicitAudioLaneCount(
  tracks: TimelineAudioTrack[],
  minLanes = 2
): number {
  let maxLane = Math.max(1, minLanes - 1);
  for (const t of tracks) {
    const lane = resolveAudioTrackLane(t);
    if (lane > maxLane) maxLane = lane;
  }
  return maxLane + 1;
}

/** A stretch of source media whose speech is heard on the timeline. */
export interface TimelineSpeechSource {
  path: string;
  /** Range in the source file. */
  startSecs: number;
  endSecs: number;
  /** Where the range is placed on the timeline. */
  timelineStartSecs: number;
  speed: number;
}

/**
 * Collects the audible speech on the timeline: unmuted video clips plus audio extracted from clips.
 * Music lanes are left out, and so are reversed clips because their speech is unintelligible.
 */
export function collectSpeechSources(
  clips: TimelineClip[],
  transitions: TimelineTransition[],
  audioTracks: TimelineAudioTrack[]
): TimelineSpeechSource[] {
  const { items } = computeTimelineLayout(clips, transitions);
  const fromClips = clips.flatMap((c, i): TimelineSpeechSource[] => {
    if (c.kind !== "video" || c.muted || c.volume <= 0 || c.reverse) return [];
    const speed = Math.max(0.25, c.speed || 1);
    const startSecs = Math.max(0, c.inSecs || 0);
    return [
      {
        path: c.path,
        startSecs,
        endSecs: startSecs + effectiveClipDuration(c) * speed,
        timelineStartSecs: items[i].startSecs,
        speed,
      },
    ];
  });
  const fromAudio = audioTracks.flatMap((a): TimelineSpeechSource[] => {
    if (a.muted || a.volume <= 0 || resolveAudioTrackLane(a) !== 0) return [];
    const startSecs = Math.max(0, a.trimInSecs || 0);
    return [
      {
        path: a.path,
        startSecs,
        endSecs: startSecs + effectiveAudioDuration(a),
        timelineStartSecs: a.startAtSecs,
        speed: 1,
      },
    ];
  });
  return [...fromClips, ...fromAudio].sort((a, b) => a.timelineStartSecs - b.timelineStartSecs);
}

/** Moves transcript cues from source time to timeline time, dropping anything outside the range. */
export function mapCuesToTimeline(
  cues: SubtitleCue[],
  source: TimelineSpeechSource
): SubtitleCue[] {
  const toTimeline = (t: number) =>
    Number((source.timelineStartSecs + (t - source.startSecs) / source.speed).toFixed(2));
  return cues
    .map((c) => ({
      text: c.text,
      startSecs: toTimeline(Math.max(source.startSecs, c.startSecs)),
      endSecs: toTimeline(Math.min(source.endSecs, c.endSecs)),
    }))
    .filter((c) => c.endSecs > c.startSecs);
}

/** Ids of generated captions start with this, which tells them apart from titles added by hand. */
export const AUTO_CAPTION_ID_PREFIX = "cap";

/** Adds generated captions, optionally replacing those of an earlier run. Other titles are kept. */
export function addAutoCaptions(
  overlays: TimelineOverlay[],
  captions: TimelineOverlay[],
  replaceExisting: boolean
): TimelineOverlay[] {
  const kept = replaceExisting
    ? overlays.filter((o) => !o.id.startsWith(`${AUTO_CAPTION_ID_PREFIX}_`))
    : overlays;
  return [...kept, ...captions];
}

/**
 * Times a line typed by hand, with the same rules as the mobile apps: it runs from the marked start
 * (or the playhead) to the playhead, for at least 1.2 s. Without media (`playhead` null) it follows
 * the last cue and its length comes from the word count. Returns null for blank text.
 */
export function createManualCue(
  cues: SubtitleCue[],
  text: string,
  markedStart: number | null,
  playhead: number | null
): SubtitleCue | null {
  const line = text.trim();
  if (!line) return null;
  const afterLast = cues.length > 0 ? Math.max(...cues.map((c) => c.endSecs)) + 0.1 : 0;
  const start = markedStart ?? playhead ?? afterLast;
  const now = playhead ?? start + Math.max(1.8, line.split(/\s+/).length * 0.4);
  const round = (n: number) => Number(n.toFixed(2));
  return { startSecs: round(start), endSecs: round(Math.max(start + 1.2, now)), text: line };
}

/** Plain transcript text, optionally with a `[mm:ss]` timestamp on each line. */
export function formatTranscript(cues: SubtitleCue[], timestamps: boolean): string {
  const spoken = cues.filter((c) => c.text.trim());
  if (!timestamps) return spoken.map((c) => c.text.trim()).join(" ");
  const pad = (n: number) => String(n).padStart(2, "0");
  return spoken
    .map((c) => {
      const s = Math.max(0, Math.floor(c.startSecs));
      const h = Math.floor(s / 3600);
      const rest = `${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}`;
      return `[${h > 0 ? `${h}:${rest}` : rest}] ${c.text.trim()}`;
    })
    .join("\n");
}
