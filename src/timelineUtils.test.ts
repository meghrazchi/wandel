import { describe, expect, it } from "vitest";
import { TimelineAudioTrack, TimelineClip } from "./types";
import {
  addAutoCaptions,
  assignAudioLanes,
  chooseRulerStep,
  collectSpeechSources,
  computeAudioTrackLiveGain,
  computeExplicitAudioLaneCount,
  computeMediaTimeForClip,
  computeProjectTotalDuration,
  computeTimelineLayout,
  computeZoomScrollLeft,
  createManualCue,
  effectiveAudioDuration,
  effectiveClipDuration,
  formatTimecode,
  formatTranscript,
  locateTimelinePosition,
  mapCuesToTimeline,
  pxToTime,
  reorderClipsWithTransitions,
  resolveAudioTrackLane,
  snapTimelineTime,
  timeToPx,
  trimClipRangeAtLocalTime,
  VOICE_EQ_BANDS,
  VOICE_EQ_PRESETS,
} from "./timelineUtils";

function makeClip(overrides: Partial<TimelineClip> = {}): TimelineClip {
  return {
    id: "c1",
    kind: "video",
    path: "/tmp/a.mp4",
    inSecs: 0,
    outSecs: 5,
    durationSecs: 5,
    sourceDurationSecs: 5,
    speed: 1,
    volume: 1,
    muted: false,
    crop: null,
    rotate: 0,
    flipH: false,
    flipV: false,
    colorFilter: "none",
    brightness: 0,
    contrast: 1,
    saturation: 1,
    vignette: false,
    kenBurns: "none",
    ...overrides,
  };
}

describe("timelineUtils", () => {
  it("computes effective clip duration for video speed and still photos", () => {
    expect(effectiveClipDuration(makeClip({ inSecs: 1, outSecs: 5, speed: 2 }))).toBe(2);
    expect(effectiveClipDuration(makeClip({ kind: "image", durationSecs: 4 }))).toBe(4);
  });

  it("computes layout with transition overlap and locates playhead accurately", () => {
    const c1 = makeClip({ id: "c1", outSecs: 4, sourceDurationSecs: 4 });
    const c2 = makeClip({ id: "c2", outSecs: 6, sourceDurationSecs: 6 });
    const layout = computeTimelineLayout([c1, c2], [{ kind: "dissolve", durationSecs: 1 }]);
    expect(layout.items[0].startSecs).toBe(0);
    expect(layout.items[1].startSecs).toBe(3);
    expect(layout.totalSecs).toBe(9);

    expect(locateTimelinePosition(layout.items, 1.5)).toEqual({ clipIndex: 0, localSecs: 1.5 });
    expect(locateTimelinePosition(layout.items, 4.5)).toEqual({ clipIndex: 1, localSecs: 1.5 });
    expect(locateTimelinePosition([], 2)).toEqual({ clipIndex: 0, localSecs: 0 });
  });

  it("converts pixels and time cleanly and adapts ruler ticks", () => {
    expect(timeToPx(3, 50)).toBe(150);
    expect(pxToTime(150, 50)).toBe(3);
    expect(chooseRulerStep(100)).toEqual({ majorSecs: 1, minorSecs: 0.25 });
    expect(chooseRulerStep(50)).toEqual({ majorSecs: 2, minorSecs: 0.5 });
    expect(chooseRulerStep(30)).toEqual({ majorSecs: 5, minorSecs: 1 });
    expect(chooseRulerStep(15)).toEqual({ majorSecs: 10, minorSecs: 2 });
  });

  it("formats MM:SS.CC timecode cleanly", () => {
    expect(formatTimecode(0)).toBe("00:00.00");
    expect(formatTimecode(72.34)).toBe("01:12.34");
    expect(formatTimecode(Number.NaN)).toBe("00:00.00");
  });

  it("snaps timeline positions magnetically when enabled", () => {
    expect(snapTimelineTime(4.92, [0, 5, 10], 0.15, true)).toBe(5);
    expect(snapTimelineTime(4.7, [0, 5, 10], 0.15, true)).toBe(4.7);
    expect(snapTimelineTime(4.92, [0, 5, 10], 0.15, false)).toBe(4.92);
  });

  it("computes live audio fade-in, fade-out, and speech ducking gain", () => {
    expect(computeAudioTrackLiveGain(1, 0.5, 10, 1, 1, false, false)).toBeCloseTo(0.5);
    expect(computeAudioTrackLiveGain(1, 9.5, 10, 1, 1, false, false)).toBeCloseTo(0.5);
    expect(computeAudioTrackLiveGain(1, 5, 10, 1, 1, true, true)).toBeCloseTo(0.3);
    expect(computeAudioTrackLiveGain(1, 5, 10, 1, 1, true, false)).toBeCloseTo(1);
  });

  it("packs overlapping audio tracks into stacked lanes and trims clips accurately", () => {
    const mkAudio = (id: string, startAtSecs: number, dur: number): TimelineAudioTrack => ({
      id,
      path: `/tmp/${id}.m4a`,
      label: id,
      startAtSecs,
      trimInSecs: 0,
      trimOutSecs: dur,
      sourceDurationSecs: dur,
      volume: 1,
      fadeInSecs: 0,
      fadeOutSecs: 0,
    });
    const a1 = mkAudio("a1", 0, 5);
    const a2 = mkAudio("a2", 2, 4);
    const a3 = mkAudio("a3", 5.5, 2);
    expect(effectiveAudioDuration(a1)).toBe(5);
    const packed = assignAudioLanes([a1, a2, a3]);
    expect(packed.laneCount).toBe(2);
    expect(packed.lanes["a1"]).toBe(0);
    expect(packed.lanes["a2"]).toBe(1);
    expect(packed.lanes["a3"]).toBe(0);

    const clip = makeClip({ inSecs: 1, outSecs: 9, sourceDurationSecs: 10, speed: 2 });
    expect(computeMediaTimeForClip(clip, 1.5)).toBe(4);
    expect(trimClipRangeAtLocalTime(clip, 1.5, "start")).toEqual({ inSecs: 4 });
    expect(trimClipRangeAtLocalTime(clip, 1.5, "end")).toEqual({ outSecs: 4 });
    expect(trimClipRangeAtLocalTime(clip, 3.99, "start")).toBeNull();
  });

  it("computes combined project duration, reorders clips cleanly, and exposes 5-band voice EQ presets", () => {
    const a1: TimelineAudioTrack = {
      id: "a1",
      path: "/tmp/a1.m4a",
      label: "BGM",
      startAtSecs: 4,
      trimInSecs: 0,
      trimOutSecs: 10,
      sourceDurationSecs: 10,
      volume: 1,
      fadeInSecs: 0,
      fadeOutSecs: 0,
    };
    expect(computeProjectTotalDuration(8, [a1])).toBe(14);
    expect(computeProjectTotalDuration(20, [a1])).toBe(20);

    const c1 = makeClip({ id: "c1" });
    const c2 = makeClip({ id: "c2" });
    const c3 = makeClip({ id: "c3" });
    const reordered = reorderClipsWithTransitions(
      [c1, c2, c3],
      [
        { kind: "dissolve", durationSecs: 0.5 },
        { kind: "smoothleft", durationSecs: 0.5 },
      ],
      0,
      2
    );
    expect(reordered.clips.map((c) => c.id)).toEqual(["c2", "c3", "c1"]);
    expect(reordered.transitions).toHaveLength(2);
    expect(VOICE_EQ_BANDS).toHaveLength(5);
    expect(VOICE_EQ_PRESETS.length).toBeGreaterThanOrEqual(5);

    const extracted: TimelineAudioTrack = {
      ...a1,
      id: "ext",
      linkedClipId: "c1",
    };
    const explicitLane: TimelineAudioTrack = {
      ...a1,
      id: "sfx",
      laneIndex: 3,
    };
    expect(resolveAudioTrackLane(extracted)).toBe(0);
    expect(resolveAudioTrackLane(a1)).toBe(1);
    expect(resolveAudioTrackLane(explicitLane)).toBe(3);
    expect(computeExplicitAudioLaneCount([extracted, a1])).toBe(2);
    expect(computeExplicitAudioLaneCount([extracted, explicitLane])).toBe(4);
  });

  it("keeps cursor timestamp anchored when zooming timeline and guards NaN inputs", () => {
    // At 50 px/s, scrollLeft=100, cursor at x=244 (200px into track after 44px header) -> time = 300/50 = 6s
    // Zooming to 100 px/s -> 6s * 100 - 200 = 400
    expect(computeZoomScrollLeft(50, 100, 100, 244, 44)).toBeCloseTo(400);
    expect(computeZoomScrollLeft(100, 50, 400, 244, 44)).toBeCloseTo(100);
    expect(timeToPx(Number.NaN, 50)).toBe(0);
    expect(pxToTime(Number.NaN, 50)).toBe(0);
    expect(chooseRulerStep(180)).toEqual({ majorSecs: 0.5, minorSecs: 0.1 });
  });
});

describe("auto captions", () => {
  const track = (o: Partial<TimelineAudioTrack>): TimelineAudioTrack => ({
    id: "a",
    path: "/tmp/a.m4a",
    label: "",
    startAtSecs: 0,
    trimInSecs: 0,
    trimOutSecs: 0,
    volume: 1,
    fadeInSecs: 0,
    fadeOutSecs: 0,
    sourceDurationSecs: 10,
    ...o,
  });

  it("collects audible clip speech and extracted audio, but not music or reversed clips", () => {
    const clips = [
      makeClip({ id: "1", path: "/a.mp4", inSecs: 2, outSecs: 6, speed: 2, sourceDurationSecs: 10 }),
      makeClip({ id: "2", path: "/b.mp4", inSecs: 0, outSecs: 5, sourceDurationSecs: 5, muted: true }),
      makeClip({ id: "3", path: "/c.mp4", inSecs: 0, outSecs: 5, sourceDurationSecs: 5, reverse: true }),
    ];
    const sources = collectSpeechSources(clips, [], [
      track({ path: "/b.m4a", startAtSecs: 2, trimInSecs: 1, trimOutSecs: 5, linkedClipId: "2" }),
      track({ path: "/music.mp3", laneIndex: 1 }),
    ]);
    expect(sources.map((s) => s.path)).toEqual(["/a.mp4", "/b.m4a"]);
    expect(sources[0]).toMatchObject({ startSecs: 2, endSecs: 6, timelineStartSecs: 0, speed: 2 });
    expect(sources[1]).toMatchObject({ startSecs: 1, endSecs: 5, timelineStartSecs: 2, speed: 1 });
  });

  it("maps cues through trim, speed and timeline position", () => {
    const source = { path: "/a.mp4", startSecs: 2, endSecs: 6, timelineStartSecs: 10, speed: 2 };
    const cues = [
      { startSecs: 1.5, endSecs: 4, text: "in" },
      { startSecs: 5, endSecs: 9, text: "clamped" },
      { startSecs: 7, endSecs: 8, text: "outside" },
    ];
    expect(mapCuesToTimeline(cues, source)).toEqual([
      { startSecs: 10, endSecs: 11, text: "in" },
      { startSecs: 11.5, endSecs: 12, text: "clamped" },
    ]);
  });

  it("replaces only earlier auto captions, never titles added by hand", () => {
    const overlay = (id: string) => ({ id, text: id, startSecs: 0, endSecs: 1 });
    const before = [overlay("ov_1"), overlay("cap_1")];
    const ids = (replace: boolean) =>
      addAutoCaptions(before, [overlay("cap_2")], replace).map((o) => o.id);
    expect(ids(true)).toEqual(["ov_1", "cap_2"]);
    expect(ids(false)).toEqual(["ov_1", "cap_1", "cap_2"]);
  });

  it("times manual lines from the marked start, the playhead or the last cue", () => {
    const cues = [{ startSecs: 0, endSecs: 4, text: "a" }];
    expect(createManualCue(cues, " hi ", 5, 9.123)).toEqual({ startSecs: 5, endSecs: 9.12, text: "hi" });
    expect(createManualCue(cues, "hi", null, 6)).toEqual({ startSecs: 6, endSecs: 7.2, text: "hi" });
    expect(createManualCue(cues, "hi", 8, 2)).toMatchObject({ startSecs: 8, endSecs: 9.2 });
    expect(createManualCue(cues, "hi", null, null)).toMatchObject({ startSecs: 4.1, endSecs: 5.9 });
    expect(createManualCue([], "one two three four five", null, null)).toMatchObject({ startSecs: 0, endSecs: 2 });
    expect(createManualCue(cues, "  ", 1, 2)).toBeNull();
  });

  it("formats transcript text with and without timestamps", () => {
    const cues = [
      { startSecs: 65.4, endSecs: 66, text: " Hello " },
      { startSecs: 3661, endSecs: 3662, text: "again" },
      { startSecs: 3663, endSecs: 3664, text: " " },
    ];
    expect(formatTranscript(cues, false)).toBe("Hello again");
    expect(formatTranscript(cues, true)).toBe("[01:05] Hello\n[1:01:01] again");
  });
});
