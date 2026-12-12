import { describe, expect, it } from "vitest";
import { DEFAULT_SETTINGS } from "./types";
import {
  buildVideoCssFilter,
  buildVideoTransformCss,
  clampSplitPercent,
  hasActiveVideoFx,
} from "./videoFilterPreview";

describe("videoFilterPreview", () => {
  it("returns 'none' for default video settings", () => {
    expect(buildVideoCssFilter(DEFAULT_SETTINGS.video)).toBe("none");
    expect(buildVideoTransformCss(DEFAULT_SETTINGS.video)).toBe("none");
    expect(hasActiveVideoFx(DEFAULT_SETTINGS.video)).toBe(false);
  });

  it("compiles color preset, tone sliders, temperature, blur, and special modes", () => {
    const css = buildVideoCssFilter({
      ...DEFAULT_SETTINGS.video,
      colorFilter: "cinematic",
      brightness: 0.2,
      contrast: 1.3,
      saturation: 1.4,
      videoGamma: 1.2,
      videoHueDeg: 25,
      videoTemperature: 0.5,
      videoBlur: 3.5,
      videoGrayscale: true,
      videoNoir: true,
      videoNegate: true,
    });
    expect(css).toContain("grayscale(1)");
    expect(css).toContain("invert(1)");
    expect(css).toContain("brightness(");
    expect(css).toContain("contrast(1.30)");
    expect(css).toContain("saturate(1.40)");
    expect(css).toContain("hue-rotate(");
    expect(css).toContain("sepia(");
    expect(css).toContain("blur(3.5px)");
  });

  it("compiles rotation and flip transforms", () => {
    const tf = buildVideoTransformCss({
      ...DEFAULT_SETTINGS.video,
      rotate: 90,
      flipHorizontal: true,
      flipVertical: true,
    });
    expect(tf).toBe("rotate(90deg) scale(-1, -1)");
  });

  it("detects active vignette, cinema bars, and speed", () => {
    expect(
      hasActiveVideoFx({ ...DEFAULT_SETTINGS.video, videoVignette: true })
    ).toBe(true);
    expect(
      hasActiveVideoFx({ ...DEFAULT_SETTINGS.video, cinemaBars: true })
    ).toBe(true);
    expect(hasActiveVideoFx({ ...DEFAULT_SETTINGS.video, speed: 1.5 })).toBe(
      true
    );
  });

  it("clamps split wipe percentages safely", () => {
    expect(clampSplitPercent(Number.NaN)).toBe(50);
    expect(clampSplitPercent(-10)).toBe(5);
    expect(clampSplitPercent(120)).toBe(95);
    expect(clampSplitPercent(42.4)).toBe(42);
  });
});
