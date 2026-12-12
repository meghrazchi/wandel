import { VideoColorFilter, VideoSettings } from "./types";

const COLOR_FILTER_CSS: Record<VideoColorFilter, string> = {
  none: "",
  cinematic: "contrast(1.12) saturate(0.88) sepia(0.14)",
  vintage: "sepia(0.38) contrast(1.06) brightness(0.96) saturate(0.85)",
  vivid: "contrast(1.12) saturate(1.42)",
  warm: "sepia(0.24) saturate(1.18) brightness(1.03)",
  cool: "hue-rotate(14deg) saturate(1.08) brightness(0.98)",
  bw_tonal: "grayscale(1) contrast(1.22)",
  super8: "sepia(0.28) contrast(1.18) saturate(0.92)",
};

/**
 * Compiles active `VideoSettings` color grading & FX parameters into a single
 * GPU-composited CSS `filter` string for 60fps real-time `<video>` playback preview.
 */
export function buildVideoCssFilter(video: VideoSettings): string {
  const parts: string[] = [];

  if (video.videoGrayscale) {
    parts.push("grayscale(1)");
  }
  if (video.videoNoir) {
    parts.push("grayscale(1) contrast(1.45) brightness(0.94)");
  }
  if (video.videoNegate) {
    parts.push("invert(1)");
  }

  const presetCss = COLOR_FILTER_CSS[video.colorFilter ?? "none"];
  if (presetCss) {
    parts.push(presetCss);
  }

  const brightness = 1 + (video.brightness ?? 0) + ((video.videoGamma ?? 1) - 1) * 0.25;
  if (Math.abs(brightness - 1) > 0.01) {
    parts.push(`brightness(${Math.max(0.1, brightness).toFixed(2)})`);
  }

  const contrast = video.contrast ?? 1;
  if (Math.abs(contrast - 1) > 0.01) {
    parts.push(`contrast(${Math.max(0.2, contrast).toFixed(2)})`);
  }

  const saturation = video.saturation ?? 1;
  if (Math.abs(saturation - 1) > 0.01) {
    parts.push(`saturate(${Math.max(0, saturation).toFixed(2)})`);
  }

  const temp = video.videoTemperature ?? 0;
  const hue = (video.videoHueDeg ?? 0) - temp * 18;
  if (Math.abs(hue) > 0.5) {
    parts.push(`hue-rotate(${hue.toFixed(1)}deg)`);
  }
  if (temp > 0.05) {
    parts.push(`sepia(${(temp * 0.35).toFixed(2)})`);
  }

  const blur = video.videoBlur ?? 0;
  if (blur > 0.1) {
    parts.push(`blur(${Math.min(20, blur).toFixed(1)}px)`);
  }

  return parts.length > 0 ? parts.join(" ") : "none";
}

/**
 * Compiles live rotation & flip settings into a CSS `transform` string.
 */
export function buildVideoTransformCss(video: VideoSettings): string {
  const ops: string[] = [];
  const rot = ((video.rotate ?? 0) % 360 + 360) % 360;
  if (rot !== 0) {
    ops.push(`rotate(${rot}deg)`);
  }
  const sx = video.flipHorizontal ? -1 : 1;
  const sy = video.flipVertical ? -1 : 1;
  if (sx !== 1 || sy !== 1) {
    ops.push(`scale(${sx}, ${sy})`);
  }
  return ops.length > 0 ? ops.join(" ") : "none";
}

/**
 * Clamps Before/After split-screen percentage to a safe interactive range.
 */
export function clampSplitPercent(value: number): number {
  if (!Number.isFinite(value)) return 50;
  return Math.min(95, Math.max(5, Math.round(value)));
}

/**
 * Returns true if any visual FX or color grading option is active on `video`.
 */
export function hasActiveVideoFx(video: VideoSettings): boolean {
  return (
    buildVideoCssFilter(video) !== "none" ||
    buildVideoTransformCss(video) !== "none" ||
    Boolean(video.videoVignette) ||
    Boolean(video.cinemaBars) ||
    Math.abs((video.speed ?? 1) - 1) > 0.01
  );
}
