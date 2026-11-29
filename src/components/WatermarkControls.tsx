import { WatermarkPosition } from "../types";

interface WatermarkControlsProps {
  position: WatermarkPosition;
  sizePercent: number;
  sizeLabel: string;
  sizeMin: number;
  sizeMax: number;
  sizeStep?: number;
  opacity: number;
  marginPx: number;
  customX?: number | null;
  customY?: number | null;
  disabled?: boolean;
  hidePosition?: boolean;
  color?: string;
  onChange: (patch: {
    position?: WatermarkPosition;
    sizePercent?: number;
    opacity?: number;
    marginPx?: number;
    customX?: number | null;
    customY?: number | null;
    color?: string;
  }) => void;
}

const GRID_POSITIONS: { id: WatermarkPosition; label: string; x: number; y: number }[] = [
  { id: "top_left", label: "Top Left", x: 0.12, y: 0.15 },
  { id: "top_center", label: "Top Center", x: 0.5, y: 0.15 },
  { id: "top_right", label: "Top Right", x: 0.88, y: 0.15 },
  { id: "middle_left", label: "Middle Left", x: 0.12, y: 0.5 },
  { id: "center", label: "Center", x: 0.5, y: 0.5 },
  { id: "middle_right", label: "Middle Right", x: 0.88, y: 0.5 },
  { id: "bottom_left", label: "Bottom Left", x: 0.12, y: 0.85 },
  { id: "bottom_center", label: "Bottom Center", x: 0.5, y: 0.85 },
  { id: "bottom_right", label: "Bottom Right", x: 0.88, y: 0.85 },
];

const QUICK_COLORS = [
  { label: "White", hex: "#ffffff" },
  { label: "Black", hex: "#111827" },
  { label: "Indigo", hex: "#4f46e5" },
  { label: "Gold", hex: "#f59e0b" },
];

export function WatermarkControls({
  position,
  sizePercent,
  sizeLabel,
  sizeMin,
  sizeMax,
  sizeStep = 1,
  opacity,
  marginPx,
  customX,
  customY,
  disabled,
  hidePosition,
  color,
  onChange,
}: WatermarkControlsProps) {
  const activeGrid = GRID_POSITIONS.find((p) => p.id === position);
  const previewX = position === "custom" ? (customX ?? 0.5) : (activeGrid?.x ?? 0.88);
  const previewY = position === "custom" ? (customY ?? 0.5) : (activeGrid?.y ?? 0.85);
  const previewWidthPct = Math.min(72, Math.max(12, (sizePercent / sizeMax) * 65 + 10));

  return (
    <div className="space-y-2 rounded-lg bg-zinc-100/80 p-2.5 dark:bg-zinc-900/70">
      {!hidePosition && (
        <div className="flex items-start gap-2.5">
          {/* 3x3 Anchor Grid */}
          <div className="shrink-0">
            <div className="mb-1 text-[10px] font-semibold text-zinc-500">
              Position
            </div>
            <div className="grid grid-cols-3 gap-1 rounded-lg border border-zinc-200 bg-white p-1 dark:border-zinc-800 dark:bg-zinc-950">
              {GRID_POSITIONS.map((pos) => {
                const selected = position === pos.id;
                return (
                  <button
                    key={pos.id}
                    type="button"
                    disabled={disabled}
                    title={pos.label}
                    onClick={() => onChange({ position: pos.id })}
                    className={`flex h-5 w-5 items-center justify-center rounded transition cursor-pointer ${
                      selected
                        ? "bg-indigo-600 text-white"
                        : "hover:bg-zinc-100 dark:hover:bg-zinc-800"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${
                        selected ? "bg-white" : "bg-zinc-400 dark:bg-zinc-500"
                      }`}
                    />
                  </button>
                );
              })}
            </div>
          </div>

          {/* Click-to-Place Live Mini-Canvas Preview */}
          <div className="min-w-0 flex-1">
            <div className="mb-1 flex items-center justify-between text-[10px] font-semibold text-zinc-500">
              <span>{position === "custom" ? "Custom (Click)" : activeGrid?.label ?? "Placement"}</span>
              <button
                type="button"
                disabled={disabled}
                onClick={() =>
                  onChange({
                    position: position === "custom" ? "bottom_right" : "custom",
                    customX: customX ?? previewX,
                    customY: customY ?? previewY,
                  })
                }
                className={`rounded px-1.5 py-0.5 text-[9px] font-semibold cursor-pointer ${
                  position === "custom"
                    ? "bg-indigo-600 text-white"
                    : "bg-zinc-200/80 text-zinc-600 hover:bg-zinc-300/70 dark:bg-zinc-800 dark:text-zinc-300"
                }`}
              >
                {position === "custom" ? "Custom On" : "Custom"}
              </button>
            </div>
            <div
              role="button"
              tabIndex={0}
              title="Click anywhere to place watermark at custom X/Y"
              onClick={(e) => {
                if (disabled) return;
                const rect = e.currentTarget.getBoundingClientRect();
                const nx = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
                const ny = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height));
                onChange({
                  position: "custom",
                  customX: Number(nx.toFixed(2)),
                  customY: Number(ny.toFixed(2)),
                });
              }}
              className="relative h-[68px] w-full overflow-hidden rounded-lg border border-zinc-200 bg-gradient-to-br from-zinc-200/80 to-zinc-300/70 dark:border-zinc-800 dark:from-zinc-800 dark:to-zinc-900 cursor-crosshair"
            >
              <div
                style={{
                  left: `${previewX * 100}%`,
                  top: `${previewY * 100}%`,
                  width: `${previewWidthPct}%`,
                  opacity: Math.max(0.25, opacity),
                  backgroundColor: color ?? "#4f46e5",
                }}
                className="pointer-events-none absolute h-2.5 -translate-x-1/2 -translate-y-1/2 rounded-xs shadow-xs transition-all duration-100"
              />
            </div>
          </div>
        </div>
      )}

      {/* Custom X / Y Fine Sliders */}
      {!hidePosition && position === "custom" && (
        <div className="grid grid-cols-2 gap-2 text-[10px] text-zinc-500">
          <div>
            <div className="flex justify-between">
              <span>X Offset</span>
              <span>{Math.round((customX ?? 0.5) * 100)}%</span>
            </div>
            <input
              type="range"
              min={0}
              max={100}
              disabled={disabled}
              value={Math.round((customX ?? 0.5) * 100)}
              onChange={(e) => onChange({ customX: Number(e.target.value) / 100 })}
              className="w-full accent-indigo-600"
            />
          </div>
          <div>
            <div className="flex justify-between">
              <span>Y Offset</span>
              <span>{Math.round((customY ?? 0.5) * 100)}%</span>
            </div>
            <input
              type="range"
              min={0}
              max={100}
              disabled={disabled}
              value={Math.round((customY ?? 0.5) * 100)}
              onChange={(e) => onChange({ customY: Number(e.target.value) / 100 })}
              className="w-full accent-indigo-600"
            />
          </div>
        </div>
      )}

      {/* Size & Opacity Sliders */}
      <div className="grid grid-cols-2 gap-2 text-[10px] text-zinc-500">
        <div>
          <div className="flex justify-between">
            <span>{sizeLabel}</span>
            <span>{sizePercent}%</span>
          </div>
          <input
            type="range"
            min={sizeMin}
            max={sizeMax}
            step={sizeStep}
            disabled={disabled}
            value={sizePercent}
            onChange={(e) => onChange({ sizePercent: Number(e.target.value) })}
            className="w-full accent-indigo-600"
          />
        </div>
        <div>
          <div className="flex justify-between">
            <span>Opacity</span>
            <span>{Math.round(opacity * 100)}%</span>
          </div>
          <input
            type="range"
            min={10}
            max={100}
            disabled={disabled}
            value={Math.round(opacity * 100)}
            onChange={(e) => onChange({ opacity: Number(e.target.value) / 100 })}
            className="w-full accent-indigo-600"
          />
        </div>
      </div>

      {/* Edge Margin & Optional Text Color */}
      <div className="flex items-center gap-2 text-[10px] text-zinc-500">
        {!hidePosition && position !== "center" && position !== "custom" && (
          <div className="min-w-0 flex-1">
            <div className="flex justify-between">
              <span>Margin</span>
              <span>{marginPx} px</span>
            </div>
            <input
              type="range"
              min={0}
              max={120}
              step={4}
              disabled={disabled}
              value={marginPx}
              onChange={(e) => onChange({ marginPx: Number(e.target.value) })}
              className="w-full accent-indigo-600"
            />
          </div>
        )}
        {color !== undefined && (
          <div className="flex shrink-0 items-center gap-1 pt-2">
            {QUICK_COLORS.map((c) => (
              <button
                key={c.hex}
                type="button"
                disabled={disabled}
                title={c.label}
                onClick={() => onChange({ color: c.hex })}
                style={{ backgroundColor: c.hex }}
                className={`h-4 w-4 rounded-full border cursor-pointer ${
                  color.toLowerCase() === c.hex
                    ? "border-indigo-500 ring-2 ring-indigo-500/40"
                    : "border-zinc-300 dark:border-zinc-700"
                }`}
              />
            ))}
            <input
              type="color"
              disabled={disabled}
              value={color}
              onChange={(e) => onChange({ color: e.target.value })}
              title="Custom text color"
              className="h-4 w-5 cursor-pointer rounded border-0 bg-transparent p-0"
            />
          </div>
        )}
      </div>
    </div>
  );
}
