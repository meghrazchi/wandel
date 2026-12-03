import { describe, expect, it } from "vitest";
import {
  alignEvenPx,
  aspectLockToRatio,
  CROP_SIZE_PRESETS,
  fitCropToPixelSize,
  fitCropToRatio,
  nudgeCropBox,
  snapCropBox,
} from "./cropUtils";

describe("cropUtils", () => {
  it("maps aspect locks to expected ratios", () => {
    expect(aspectLockToRatio("free", 1920, 1080)).toBeNull();
    expect(aspectLockToRatio("original", 1920, 1080)).toBeCloseTo(16 / 9);
    expect(aspectLockToRatio("original", 1920, 0)).toBe(1);
    expect(aspectLockToRatio("1:1", 1920, 1080)).toBe(1);
    expect(aspectLockToRatio("4:5", 1920, 1080)).toBeCloseTo(0.8);
    expect(aspectLockToRatio("3:2", 1920, 1080)).toBeCloseTo(1.5);
    expect(aspectLockToRatio("4:3", 1920, 1080)).toBeCloseTo(4 / 3);
    expect(aspectLockToRatio("16:9", 1920, 1080)).toBeCloseTo(16 / 9);
    expect(aspectLockToRatio("9:16", 1920, 1080)).toBeCloseTo(9 / 16);
    expect(CROP_SIZE_PRESETS.length).toBeGreaterThanOrEqual(7);
  });

  it("aligns pixel sizes to even values for H.264/H.265 video", () => {
    expect(alignEvenPx(801, 1920)).toBe(800);
    expect(alignEvenPx(1, 1920)).toBe(2);
    expect(alignEvenPx(2000, 1920)).toBe(1920);
  });

  it("fits crop boxes to aspect ratios and exact pixel sizes", () => {
    const base = { x: 0.1, y: 0.1, width: 0.8, height: 0.8 };
    expect(fitCropToRatio(base, null, 1920, 1080)).toEqual(base);

    const sq = fitCropToRatio(base, 1, 1920, 1080);
    expect(Math.round(sq.width * 1920)).toBeCloseTo(Math.round(sq.height * 1080), -1);

    const wide = fitCropToRatio({ x: 0, y: 0, width: 1, height: 1 }, 3, 1000, 1000);
    expect(wide.width).toBeCloseTo(1);
    expect(wide.height).toBeCloseTo(1 / 3);

    const exact = fitCropToPixelSize(base, 800, 600, 1920, 1080, false);
    expect(exact.exactFit).toBe(true);
    expect(Math.round(exact.crop.width * 1920)).toBe(800);
    expect(Math.round(exact.crop.height * 1080)).toBe(600);

    const exactEven = fitCropToPixelSize(base, 801, 601, 1920, 1080, true);
    expect(exactEven.exactFit).toBe(true);
    expect(Math.round(exactEven.crop.width * 1920)).toBe(800);
    expect(Math.round(exactEven.crop.height * 1080)).toBe(600);

    const oversized = fitCropToPixelSize(base, 1920, 1080, 800, 800, false);
    expect(oversized.exactFit).toBe(false);
    expect(oversized.crop.width).toBeCloseTo(1);
    expect(oversized.crop.height).toBeCloseTo(9 / 16);

    const invalid = fitCropToPixelSize(base, 0, 600, 1920, 1080);
    expect(invalid.exactFit).toBe(false);
  });

  it("nudges and magnetically snaps crop boxes", () => {
    const box = { x: 0.25, y: 0.25, width: 0.5, height: 0.5 };
    expect(nudgeCropBox(box, 10, -10, 0, 0)).toEqual(box);
    const nudged = nudgeCropBox(box, 10, -10, 1000, 1000);
    expect(nudged.x).toBeCloseTo(0.26);
    expect(nudged.y).toBeCloseTo(0.24);

    // Near center snaps cleanly to exact center
    const nearCenter = { x: 0.253, y: 0.248, width: 0.5, height: 0.5 };
    const snapC = snapCropBox(nearCenter, 1000, 1000, 6);
    expect(snapC.snappedX).toBe(true);
    expect(snapC.snappedY).toBe(true);
    expect(snapC.crop.x).toBeCloseTo(0.25);
    expect(snapC.crop.y).toBeCloseTo(0.25);

    // Near top-left & bottom-right edges snap cleanly
    const nearTL = snapCropBox({ x: 0.003, y: 0.003, width: 0.4, height: 0.4 }, 1000, 1000, 6);
    expect(nearTL.crop.x).toBe(0);
    expect(nearTL.crop.y).toBe(0);

    const nearBR = snapCropBox({ x: 0.597, y: 0.597, width: 0.4, height: 0.4 }, 1000, 1000, 6);
    expect(nearBR.crop.x).toBeCloseTo(0.6);
    expect(nearBR.crop.y).toBeCloseTo(0.6);

    const invalidSnap = snapCropBox(box, 0, 0);
    expect(invalidSnap.snappedX).toBe(false);
  });
});
