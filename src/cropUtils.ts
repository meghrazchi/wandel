import { NormalizedCrop } from "./types";

export type CropAspectLock =
  | "free"
  | "original"
  | "1:1"
  | "4:5"
  | "3:2"
  | "4:3"
  | "16:9"
  | "9:16";

export type CropGuideMode = "thirds" | "golden" | "crosshair" | "off";

export interface CropSizePreset {
  id: string;
  label: string;
  width: number;
  height: number;
}

export const CROP_SIZE_PRESETS: CropSizePreset[] = [
  { id: "fhd", label: "1920×1080", width: 1920, height: 1080 },
  { id: "hd", label: "1280×720", width: 1280, height: 720 },
  { id: "reels", label: "1080×1920", width: 1080, height: 1920 },
  { id: "square", label: "1080×1080", width: 1080, height: 1080 },
  { id: "ig_port", label: "1080×1350", width: 1080, height: 1350 },
  { id: "social", label: "1200×628", width: 1200, height: 628 },
  { id: "svga", label: "800×600", width: 800, height: 600 },
];

export const MIN_CROP_NORM = 0.05;

export function aspectLockToRatio(
  lock: CropAspectLock,
  mediaW: number,
  mediaH: number
): number | null {
  switch (lock) {
    case "free":
      return null;
    case "original":
      return mediaH > 0 ? mediaW / mediaH : 1;
    case "1:1":
      return 1;
    case "4:5":
      return 4 / 5;
    case "3:2":
      return 3 / 2;
    case "4:3":
      return 4 / 3;
    case "16:9":
      return 16 / 9;
    case "9:16":
      return 9 / 16;
  }
}

export function alignEvenPx(value: number, maxVal: number): number {
  const clamped = Math.max(2, Math.min(maxVal, Math.round(value)));
  const even = clamped - (clamped % 2);
  return Math.max(2, even);
}

export function fitCropToRatio(
  crop: NormalizedCrop,
  targetPixelRatio: number | null,
  mediaW: number,
  mediaH: number
): NormalizedCrop {
  if (!targetPixelRatio || mediaW <= 0 || mediaH <= 0) return crop;
  const mediaAspect = mediaW / mediaH;
  const normRatio = targetPixelRatio / mediaAspect;
  const cx = crop.x + crop.width / 2;
  const cy = crop.y + crop.height / 2;

  let nw = crop.width;
  let nh = nw / normRatio;
  if (nh > 1) {
    nh = 1;
    nw = nh * normRatio;
  }
  if (nw > 1) {
    nw = 1;
    nh = nw / normRatio;
  }
  nw = Math.max(MIN_CROP_NORM, Math.min(1, nw));
  nh = Math.max(MIN_CROP_NORM, Math.min(1, nh));
  const nx = Math.max(0, Math.min(1 - nw, cx - nw / 2));
  const ny = Math.max(0, Math.min(1 - nh, cy - nh / 2));
  return { x: nx, y: ny, width: nw, height: nh };
}

/**
 * Fits a crop box to an exact target pixel size (`targetW x targetH`) centered on the current
 * selection. If the target size fits within `(mediaW, mediaH)`, returns an exact 1:1 pixel window
 * (`exactFit = true`); otherwise fits the largest aspect-matched rectangle inside the media
 * (`exactFit = false`).
 */
export function fitCropToPixelSize(
  crop: NormalizedCrop,
  targetW: number,
  targetH: number,
  mediaW: number,
  mediaH: number,
  evenAlign = false
): { crop: NormalizedCrop; exactFit: boolean } {
  if (mediaW <= 0 || mediaH <= 0 || targetW <= 0 || targetH <= 0) {
    return { crop, exactFit: false };
  }
  const cx = crop.x + crop.width / 2;
  const cy = crop.y + crop.height / 2;

  if (targetW <= mediaW && targetH <= mediaH) {
    const wPx = evenAlign ? alignEvenPx(targetW, mediaW) : Math.round(targetW);
    const hPx = evenAlign ? alignEvenPx(targetH, mediaH) : Math.round(targetH);
    const nw = Math.max(MIN_CROP_NORM, Math.min(1, wPx / mediaW));
    const nh = Math.max(MIN_CROP_NORM, Math.min(1, hPx / mediaH));
    const nx = Math.max(0, Math.min(1 - nw, cx - nw / 2));
    const ny = Math.max(0, Math.min(1 - nh, cy - nh / 2));
    return { crop: { x: nx, y: ny, width: nw, height: nh }, exactFit: true };
  }

  // Target exceeds source dimensions: fit the largest rectangle with the exact target aspect ratio
  const ratio = targetW / targetH;
  const fitted = fitCropToRatio({ x: 0, y: 0, width: 1, height: 1 }, ratio, mediaW, mediaH);
  return { crop: fitted, exactFit: false };
}

/**
 * Nudges a crop box by `(dxPx, dyPx)` pixels, clamping cleanly inside `[0, 1]`.
 */
export function nudgeCropBox(
  crop: NormalizedCrop,
  dxPx: number,
  dyPx: number,
  mediaW: number,
  mediaH: number
): NormalizedCrop {
  if (mediaW <= 0 || mediaH <= 0) return crop;
  const nx = Math.max(0, Math.min(1 - crop.width, crop.x + dxPx / mediaW));
  const ny = Math.max(0, Math.min(1 - crop.height, crop.y + dyPx / mediaH));
  return { ...crop, x: nx, y: ny };
}

/**
 * Applies gentle magnetic snapping to center X/Y and outer edges within `thresholdPx` pixels.
 */
export function snapCropBox(
  crop: NormalizedCrop,
  mediaW: number,
  mediaH: number,
  thresholdPx = 6
): { crop: NormalizedCrop; snappedX: boolean; snappedY: boolean } {
  if (mediaW <= 0 || mediaH <= 0) {
    return { crop, snappedX: false, snappedY: false };
  }
  const tx = thresholdPx / mediaW;
  const ty = thresholdPx / mediaH;
  let { x, y } = crop;
  let snappedX = false;
  let snappedY = false;

  const centerX = 0.5 - crop.width / 2;
  const centerY = 0.5 - crop.height / 2;

  if (Math.abs(x) <= tx) {
    x = 0;
  } else if (Math.abs(x + crop.width - 1) <= tx) {
    x = 1 - crop.width;
  } else if (Math.abs(x - centerX) <= tx) {
    x = centerX;
    snappedX = true;
  }

  if (Math.abs(y) <= ty) {
    y = 0;
  } else if (Math.abs(y + crop.height - 1) <= ty) {
    y = 1 - crop.height;
  } else if (Math.abs(y - centerY) <= ty) {
    y = centerY;
    snappedY = true;
  }

  return { crop: { ...crop, x, y }, snappedX, snappedY };
}
