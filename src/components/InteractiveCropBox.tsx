import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeftRight, Crosshair, Grid3x3, Lock, Maximize2, Unlock } from "lucide-react";
import { NormalizedCrop } from "../types";
import {
  alignEvenPx,
  aspectLockToRatio,
  CROP_SIZE_PRESETS,
  CropAspectLock,
  CropGuideMode,
  fitCropToPixelSize,
  fitCropToRatio,
  MIN_CROP_NORM,
  nudgeCropBox,
  snapCropBox,
} from "../cropUtils";

export type { CropAspectLock, CropGuideMode };

type DragHandle =
  | "move"
  | "draw"
  | "nw"
  | "n"
  | "ne"
  | "e"
  | "se"
  | "s"
  | "sw"
  | "w";

interface InteractiveCropOverlayProps {
  crop: NormalizedCrop;
  onChange: (next: NormalizedCrop) => void;
  mediaWidth: number;
  mediaHeight: number;
  aspectLock: CropAspectLock;
  sizeLocked?: boolean;
  guideMode?: CropGuideMode;
  evenAlign?: boolean;
}

export function InteractiveCropOverlay({
  crop,
  onChange,
  mediaWidth,
  mediaHeight,
  aspectLock,
  sizeLocked = false,
  guideMode = "thirds",
  evenAlign = false,
}: InteractiveCropOverlayProps) {
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{
    handle: DragHandle;
    startX: number;
    startY: number;
    startCrop: NormalizedCrop;
  } | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [snapGuides, setSnapGuides] = useState<{ x: boolean; y: boolean }>({
    x: false,
    y: false,
  });

  const pixelRatio = aspectLockToRatio(aspectLock, mediaWidth, mediaHeight);
  const normRatio =
    pixelRatio && mediaWidth > 0 && mediaHeight > 0
      ? pixelRatio / (mediaWidth / mediaHeight)
      : null;

  const beginDrag = useCallback(
    (handle: DragHandle, e: React.MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      overlayRef.current?.focus();
      const rect = overlayRef.current?.getBoundingClientRect();
      if (!rect || rect.width === 0 || rect.height === 0) return;
      const nx = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
      const ny = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
      dragRef.current = {
        handle,
        startX: nx,
        startY: ny,
        startCrop: crop,
      };
      setIsDragging(true);
    },
    [crop]
  );

  useEffect(() => {
    if (!isDragging) return;

    const onMove = (e: MouseEvent) => {
      const state = dragRef.current;
      const rect = overlayRef.current?.getBoundingClientRect();
      if (!state || !rect || rect.width === 0 || rect.height === 0) return;

      const curX = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
      const curY = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
      const dx = curX - state.startX;
      const dy = curY - state.startY;
      const sc = state.startCrop;

      if (state.handle === "move") {
        const raw = {
          x: Math.max(0, Math.min(1 - sc.width, sc.x + dx)),
          y: Math.max(0, Math.min(1 - sc.height, sc.y + dy)),
          width: sc.width,
          height: sc.height,
        };
        if (e.altKey) {
          setSnapGuides({ x: false, y: false });
          onChange(raw);
        } else {
          const snapped = snapCropBox(raw, mediaWidth, mediaHeight, 6);
          setSnapGuides({ x: snapped.snappedX, y: snapped.snappedY });
          onChange(snapped.crop);
        }
        return;
      }

      setSnapGuides({ x: false, y: false });

      if (state.handle === "draw") {
        if (sizeLocked) return;
        let w = Math.abs(curX - state.startX);
        let h = Math.abs(curY - state.startY);
        if (normRatio) {
          h = w / normRatio;
        }
        let x = curX >= state.startX ? state.startX : state.startX - w;
        let y = curY >= state.startY ? state.startY : state.startY - h;
        if (x < 0) {
          w += x;
          x = 0;
        }
        if (y < 0) {
          h += y;
          y = 0;
        }
        if (x + w > 1) w = 1 - x;
        if (y + h > 1) h = 1 - y;
        if (normRatio) {
          if (w / normRatio > h) {
            w = h * normRatio;
          } else {
            h = w / normRatio;
          }
        }
        if (w >= MIN_CROP_NORM && h >= MIN_CROP_NORM) {
          onChange({ x, y, width: w, height: h });
        }
        return;
      }

      if (sizeLocked) return;

      let left = sc.x;
      let top = sc.y;
      let right = sc.x + sc.width;
      let bottom = sc.y + sc.height;

      const h = state.handle;
      if (h.includes("w")) left = Math.max(0, Math.min(right - MIN_CROP_NORM, sc.x + dx));
      if (h.includes("e"))
        right = Math.min(1, Math.max(left + MIN_CROP_NORM, sc.x + sc.width + dx));
      if (h.includes("n")) top = Math.max(0, Math.min(bottom - MIN_CROP_NORM, sc.y + dy));
      if (h.includes("s"))
        bottom = Math.min(1, Math.max(top + MIN_CROP_NORM, sc.y + sc.height + dy));

      let nw = right - left;
      let nh = bottom - top;

      if (normRatio) {
        if (h === "n" || h === "s") {
          nw = nh * normRatio;
          const cx = (left + right) / 2;
          left = Math.max(0, Math.min(1 - nw, cx - nw / 2));
          if (nw > 1) {
            nw = 1;
            nh = nw / normRatio;
          }
        } else {
          nh = nw / normRatio;
          if (h.includes("n")) {
            top = bottom - nh;
            if (top < 0) {
              top = 0;
              nh = bottom;
              nw = nh * normRatio;
              if (h.includes("w")) left = right - nw;
            }
          } else if (top + nh > 1) {
            nh = 1 - top;
            nw = nh * normRatio;
            if (h.includes("w")) left = right - nw;
          }
        }
      }

      left = Math.max(0, Math.min(1 - MIN_CROP_NORM, left));
      top = Math.max(0, Math.min(1 - MIN_CROP_NORM, top));
      nw = Math.max(MIN_CROP_NORM, Math.min(1 - left, nw));
      nh = Math.max(MIN_CROP_NORM, Math.min(1 - top, nh));
      onChange({ x: left, y: top, width: nw, height: nh });
    };

    const onUp = () => {
      dragRef.current = null;
      setIsDragging(false);
      setSnapGuides({ x: false, y: false });
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [isDragging, mediaHeight, mediaWidth, normRatio, onChange, sizeLocked]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    const step = e.shiftKey ? 10 : 1;
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      onChange(nudgeCropBox(crop, -step, 0, mediaWidth, mediaHeight));
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      onChange(nudgeCropBox(crop, step, 0, mediaWidth, mediaHeight));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      onChange(nudgeCropBox(crop, 0, -step, mediaWidth, mediaHeight));
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      onChange(nudgeCropBox(crop, 0, step, mediaWidth, mediaHeight));
    }
  };

  const rawPxW = Math.max(1, Math.round(crop.width * mediaWidth));
  const rawPxH = Math.max(1, Math.round(crop.height * mediaHeight));
  const pxW = evenAlign ? alignEvenPx(rawPxW, Math.max(2, mediaWidth)) : rawPxW;
  const pxH = evenAlign ? alignEvenPx(rawPxH, Math.max(2, mediaHeight)) : rawPxH;
  const areaPct = Math.round(crop.width * crop.height * 100);

  const handles: { id: DragHandle; cls: string; cursor: string }[] = [
    { id: "nw", cls: "-left-1.5 -top-1.5 h-3 w-3 rounded-sm", cursor: "nwse-resize" },
    { id: "n", cls: "left-1/2 -top-1 h-2 w-6 -translate-x-1/2 rounded-full", cursor: "ns-resize" },
    { id: "ne", cls: "-right-1.5 -top-1.5 h-3 w-3 rounded-sm", cursor: "nesw-resize" },
    { id: "e", cls: "-right-1 top-1/2 h-6 w-2 -translate-y-1/2 rounded-full", cursor: "ew-resize" },
    { id: "se", cls: "-bottom-1.5 -right-1.5 h-3 w-3 rounded-sm", cursor: "nwse-resize" },
    { id: "s", cls: "left-1/2 -bottom-1 h-2 w-6 -translate-x-1/2 rounded-full", cursor: "ns-resize" },
    { id: "sw", cls: "-bottom-1.5 -left-1.5 h-3 w-3 rounded-sm", cursor: "nesw-resize" },
    { id: "w", cls: "-left-1 top-1/2 h-6 w-2 -translate-y-1/2 rounded-full", cursor: "ew-resize" },
  ];

  return (
    <div
      ref={overlayRef}
      tabIndex={0}
      onKeyDown={handleKeyDown}
      onMouseDown={(e) => beginDrag(sizeLocked ? "move" : "draw", e)}
      className={`absolute inset-0 select-none outline-none ${
        sizeLocked ? "cursor-move" : "cursor-crosshair"
      }`}
    >
      {/* Magnetic Center Snap Guides */}
      {snapGuides.x && (
        <div className="pointer-events-none absolute inset-y-0 left-1/2 z-10 w-px bg-emerald-400/90" />
      )}
      {snapGuides.y && (
        <div className="pointer-events-none absolute inset-x-0 top-1/2 z-10 h-px bg-emerald-400/90" />
      )}

      {/* Active Crop Frame */}
      <div
        onMouseDown={(e) => beginDrag("move", e)}
        onDoubleClick={(e) => {
          e.stopPropagation();
          onChange({ x: 0, y: 0, width: 1, height: 1 });
        }}
        style={{
          left: `${crop.x * 100}%`,
          top: `${crop.y * 100}%`,
          width: `${crop.width * 100}%`,
          height: `${crop.height * 100}%`,
        }}
        className={`absolute cursor-move border-2 shadow-[0_0_0_9999px_rgba(0,0,0,0.52)] ${
          sizeLocked ? "border-amber-400" : "border-indigo-400"
        }`}
      >
        {/* Composition Guides */}
        {guideMode === "thirds" && (
          <div className="pointer-events-none absolute inset-0">
            <div className="absolute inset-y-0 left-1/3 w-px bg-white/35" />
            <div className="absolute inset-y-0 left-2/3 w-px bg-white/35" />
            <div className="absolute inset-x-0 top-1/3 h-px bg-white/35" />
            <div className="absolute inset-x-0 top-2/3 h-px bg-white/35" />
          </div>
        )}
        {guideMode === "golden" && (
          <div className="pointer-events-none absolute inset-0">
            <div className="absolute inset-y-0 left-[38.2%] w-px bg-amber-300/45" />
            <div className="absolute inset-y-0 left-[61.8%] w-px bg-amber-300/45" />
            <div className="absolute inset-x-0 top-[38.2%] h-px bg-amber-300/45" />
            <div className="absolute inset-x-0 top-[61.8%] h-px bg-amber-300/45" />
          </div>
        )}
        {guideMode === "crosshair" && (
          <div className="pointer-events-none absolute inset-0">
            <div className="absolute inset-y-0 left-1/2 w-px bg-white/45" />
            <div className="absolute inset-x-0 top-1/2 h-px bg-white/45" />
          </div>
        )}

        {/* Live Pixel Dimensions HUD */}
        {mediaWidth > 0 && mediaHeight > 0 && (
          <div className="pointer-events-none absolute left-1.5 top-1.5 flex items-center gap-1.5 rounded bg-black/75 px-1.5 py-0.5 text-[10px] font-semibold text-white backdrop-blur-sm">
            <span>
              {pxW} × {pxH} px
            </span>
            <span className="text-zinc-300">({areaPct}%)</span>
            {evenAlign && <span className="text-emerald-300">2px</span>}
            {sizeLocked && <span className="text-amber-300">LOCK</span>}
          </div>
        )}

        {/* 8 Interactive Corner & Edge Resize Handles (hidden when Fixed Size is locked) */}
        {!sizeLocked &&
          handles.map((h) => (
            <div
              key={h.id}
              onMouseDown={(e) => beginDrag(h.id, e)}
              style={{ cursor: h.cursor }}
              className={`absolute ${h.cls} border border-indigo-600 bg-white shadow-sm`}
            />
          ))}
      </div>
    </div>
  );
}

interface CropToolbarProps {
  crop: NormalizedCrop;
  onChange: (next: NormalizedCrop) => void;
  mediaWidth: number;
  mediaHeight: number;
  aspectLock: CropAspectLock;
  onAspectLockChange: (lock: CropAspectLock) => void;
  sizeLocked?: boolean;
  onSizeLockedChange?: (locked: boolean) => void;
  guideMode?: CropGuideMode;
  onGuideModeChange?: (mode: CropGuideMode) => void;
  evenAlign?: boolean;
}

const ASPECT_OPTIONS: { id: CropAspectLock; label: string }[] = [
  { id: "free", label: "Free" },
  { id: "original", label: "Orig" },
  { id: "1:1", label: "1:1" },
  { id: "4:5", label: "4:5" },
  { id: "3:2", label: "3:2" },
  { id: "4:3", label: "4:3" },
  { id: "16:9", label: "16:9" },
  { id: "9:16", label: "9:16" },
];

const GUIDE_CYCLE: CropGuideMode[] = ["thirds", "golden", "crosshair", "off"];

export function CropToolbar({
  crop,
  onChange,
  mediaWidth,
  mediaHeight,
  aspectLock,
  onAspectLockChange,
  sizeLocked = false,
  onSizeLockedChange,
  guideMode = "thirds",
  onGuideModeChange,
  evenAlign = false,
}: CropToolbarProps) {
  const [sizeStatus, setSizeStatus] = useState<string | null>(null);
  const safeW = Math.max(1, mediaWidth);
  const safeH = Math.max(1, mediaHeight);

  const pxX = Math.round(crop.x * safeW);
  const pxY = Math.round(crop.y * safeH);
  const rawW = Math.max(1, Math.round(crop.width * safeW));
  const rawH = Math.max(1, Math.round(crop.height * safeH));
  const pxW = evenAlign ? alignEvenPx(rawW, Math.max(2, safeW)) : rawW;
  const pxH = evenAlign ? alignEvenPx(rawH, Math.max(2, safeH)) : rawH;

  const applyRatio = (lock: CropAspectLock) => {
    setSizeStatus(null);
    onSizeLockedChange?.(false);
    onAspectLockChange(lock);
    const r = aspectLockToRatio(lock, safeW, safeH);
    if (r) {
      onChange(fitCropToRatio(crop, r, safeW, safeH));
    }
  };

  const applyTargetSize = (targetW: number, targetH: number) => {
    const res = fitCropToPixelSize(crop, targetW, targetH, safeW, safeH, evenAlign);
    onAspectLockChange("free");
    onChange(res.crop);
    if (res.exactFit) {
      onSizeLockedChange?.(true);
      setSizeStatus(`Exact ${targetW}×${targetH} px window`);
    } else {
      onSizeLockedChange?.(false);
      setSizeStatus(`Aspect-matched (${targetW}×${targetH} > source)`);
    }
  };

  const swapOrientation = () => {
    setSizeStatus(null);
    const swapMap: Partial<Record<CropAspectLock, CropAspectLock>> = {
      "16:9": "9:16",
      "9:16": "16:9",
    };
    const nextLock = swapMap[aspectLock];
    if (nextLock) {
      applyRatio(nextLock);
      return;
    }
    const curPixelRatio = (crop.width * safeW) / Math.max(1, crop.height * safeH);
    onChange(fitCropToRatio(crop, 1 / curPixelRatio, safeW, safeH));
  };

  const centerBox = () => {
    onChange({
      ...crop,
      x: Math.max(0, (1 - crop.width) / 2),
      y: Math.max(0, (1 - crop.height) / 2),
    });
  };

  const cycleGuide = () => {
    if (!onGuideModeChange) return;
    const idx = GUIDE_CYCLE.indexOf(guideMode);
    onGuideModeChange(GUIDE_CYCLE[(idx + 1) % GUIDE_CYCLE.length]);
  };

  return (
    <div className="space-y-2">
      {/* Row 1: Aspect Ratio Lock + Utility Actions */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1">
          {ASPECT_OPTIONS.map((opt) => (
            <button
              key={opt.id}
              type="button"
              onClick={() => applyRatio(opt.id)}
              className={`rounded-md px-2 py-1 text-[10px] font-semibold cursor-pointer ${
                aspectLock === opt.id && !sizeLocked
                  ? "bg-indigo-600 text-white"
                  : "border border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {onSizeLockedChange && (
            <button
              type="button"
              onClick={() => onSizeLockedChange(!sizeLocked)}
              title="Lock exact pixel size while dragging"
              className={`inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[10px] font-semibold cursor-pointer ${
                sizeLocked
                  ? "border-amber-500 bg-amber-500 text-white"
                  : "border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400"
              }`}
            >
              {sizeLocked ? <Lock className="h-3 w-3" /> : <Unlock className="h-3 w-3" />}
              Lock Size
            </button>
          )}
          <button
            type="button"
            onClick={swapOrientation}
            title="Swap portrait / landscape orientation"
            className="inline-flex items-center gap-1 rounded-md border border-zinc-200 bg-white px-2 py-1 text-[10px] font-semibold text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
          >
            <ArrowLeftRight className="h-3 w-3" />
            Swap
          </button>
          <button
            type="button"
            onClick={centerBox}
            title="Center crop box"
            className="inline-flex items-center gap-1 rounded-md border border-zinc-200 bg-white px-2 py-1 text-[10px] font-semibold text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
          >
            <Crosshair className="h-3 w-3" />
            Center
          </button>
          <button
            type="button"
            onClick={() => {
              setSizeStatus(null);
              onSizeLockedChange?.(false);
              onChange({ x: 0, y: 0, width: 1, height: 1 });
            }}
            title="Reset to full frame (100%)"
            className="inline-flex items-center gap-1 rounded-md border border-zinc-200 bg-white px-2 py-1 text-[10px] font-semibold text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
          >
            <Maximize2 className="h-3 w-3" />
            Full
          </button>
          {onGuideModeChange && (
            <button
              type="button"
              onClick={cycleGuide}
              title="Cycle composition guide (Thirds / Golden / Crosshair / Off)"
              className="inline-flex items-center gap-1 rounded-md border border-zinc-200 bg-white px-2 py-1 text-[10px] font-semibold capitalize text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 cursor-pointer"
            >
              <Grid3x3 className="h-3 w-3" />
              {guideMode}
            </button>
          )}
        </div>
      </div>

      {/* Row 2: Target Screen Pixel Size Presets */}
      {mediaWidth > 0 && mediaHeight > 0 && (
        <div className="flex flex-wrap items-center gap-1">
          <span className="mr-1 text-[10px] font-semibold text-zinc-500">
            Target Size:
          </span>
          {CROP_SIZE_PRESETS.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => applyTargetSize(p.width, p.height)}
              className="rounded-md border border-zinc-200 bg-white px-1.5 py-0.5 text-[10px] font-medium text-zinc-600 hover:border-indigo-400 hover:text-indigo-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 dark:hover:text-indigo-400 cursor-pointer"
            >
              {p.label}
            </button>
          ))}
          {sizeStatus && (
            <span className="ml-auto text-[10px] font-medium text-indigo-600 dark:text-indigo-400">
              {sizeStatus}
            </span>
          )}
        </div>
      )}

      {/* Row 3: Exact Pixel Numeric Controls (X, Y, W, H px) */}
      {mediaWidth > 0 && mediaHeight > 0 && (
        <div className="grid grid-cols-4 gap-2 text-[10px] text-zinc-500">
          <label className="flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900">
            <span className="font-semibold">X</span>
            <input
              type="number"
              min={0}
              max={Math.max(0, safeW - pxW)}
              value={pxX}
              onChange={(e) => {
                const v = Math.max(0, Math.min(safeW - pxW, Number(e.target.value) || 0));
                onChange({ ...crop, x: v / safeW });
              }}
              className="w-full bg-transparent text-right text-zinc-900 outline-none dark:text-zinc-100"
            />
          </label>
          <label className="flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900">
            <span className="font-semibold">Y</span>
            <input
              type="number"
              min={0}
              max={Math.max(0, safeH - pxH)}
              value={pxY}
              onChange={(e) => {
                const v = Math.max(0, Math.min(safeH - pxH, Number(e.target.value) || 0));
                onChange({ ...crop, y: v / safeH });
              }}
              className="w-full bg-transparent text-right text-zinc-900 outline-none dark:text-zinc-100"
            />
          </label>
          <label className="flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900">
            <span className="font-semibold">W</span>
            <input
              type="number"
              min={16}
              max={Math.max(16, safeW - pxX)}
              value={pxW}
              onChange={(e) => {
                const raw = Math.max(16, Math.min(safeW - pxX, Number(e.target.value) || 16));
                const v = evenAlign ? alignEvenPx(raw, safeW - pxX) : raw;
                onChange({ ...crop, width: v / safeW });
              }}
              className="w-full bg-transparent text-right text-zinc-900 outline-none dark:text-zinc-100"
            />
          </label>
          <label className="flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900">
            <span className="font-semibold">H</span>
            <input
              type="number"
              min={16}
              max={Math.max(16, safeH - pxY)}
              value={pxH}
              onChange={(e) => {
                const raw = Math.max(16, Math.min(safeH - pxY, Number(e.target.value) || 16));
                const v = evenAlign ? alignEvenPx(raw, safeH - pxY) : raw;
                onChange({ ...crop, height: v / safeH });
              }}
              className="w-full bg-transparent text-right text-zinc-900 outline-none dark:text-zinc-100"
            />
          </label>
        </div>
      )}
    </div>
  );
}
