import { describe, expect, it } from "vitest";
import { TimelineClip } from "./types";
import {
  chooseRulerStep,
  computeAudioTrackLiveGain,
  computeTimelineLayout,
  effectiveClipDuration,
  formatTimecode,
  locateTimelinePosition,
  pxToTime,
  snapTimelineTime,
  timeToPx,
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
});
