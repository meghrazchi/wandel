import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Loader2, Sparkles } from "lucide-react";
import { FILTER_CATALOG, ImageFilterPreset } from "../types";

interface FilterPreviewThumb {
  id: string;
  dataUrl: string;
}

interface FilterGalleryProps {
  activeFilter: ImageFilterPreset;
  intensity?: number;
  previewImagePath?: string | null;
  disabled?: boolean;
  onSelect: (filter: ImageFilterPreset) => void;
  onChangeIntensity?: (intensity: number) => void;
}

export function FilterGallery({
  activeFilter,
  intensity = 1,
  previewImagePath,
  disabled,
  onSelect,
  onChangeIntensity,
}: FilterGalleryProps) {
  const [category, setCategory] = useState<"all" | "classic" | "film" | "creative">("all");
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!previewImagePath) {
      setThumbs({});
      return;
    }
    let cancelled = false;
    setLoading(true);
    invoke<FilterPreviewThumb[]>("preview_filter_thumbnails", {
      path: previewImagePath,
      maxEdgePx: 140,
    })
      .then((list) => {
        if (cancelled) return;
        const map: Record<string, string> = {};
        for (const item of list) {
          map[item.id] = item.dataUrl;
        }
        setThumbs(map);
      })
      .catch(() => {
        if (!cancelled) setThumbs({});
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [previewImagePath]);

  const visibleFilters = useMemo(() => {
    if (category === "all") return FILTER_CATALOG;
    return FILTER_CATALOG.filter((f) => f.id === "none" || f.category === category);
  }, [category]);

  const activeEntry = useMemo(
    () => FILTER_CATALOG.find((f) => f.id === activeFilter),
    [activeFilter]
  );

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between">
        <span className="flex items-center gap-1 text-[10px] font-semibold text-zinc-500">
          <Sparkles className="h-3 w-3 text-indigo-500" />
          Filter Presets ({FILTER_CATALOG.length - 1})
        </span>
        {loading && <Loader2 className="h-3 w-3 animate-spin text-indigo-500" />}
      </div>

      {/* Category Pills */}
      <div className="grid grid-cols-4 gap-1 rounded-lg bg-zinc-100 p-0.5 dark:bg-zinc-900">
        {(
          [
            { id: "all", label: "All" },
            { id: "classic", label: "Classic" },
            { id: "film", label: "Film" },
            { id: "creative", label: "Creative" },
          ] as const
        ).map((tab) => (
          <button
            key={tab.id}
            type="button"
            disabled={disabled}
            onClick={() => setCategory(tab.id)}
            className={`rounded-md py-1 text-[10px] font-semibold transition cursor-pointer ${
              category === tab.id
                ? "bg-white text-indigo-600 shadow-xs dark:bg-zinc-800 dark:text-indigo-400"
                : "text-zinc-500 hover:text-zinc-700 dark:hover:text-zinc-300"
            }`}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {/* Live Preview Grid */}
      <div className="grid max-h-56 grid-cols-3 gap-1.5 overflow-y-auto pr-0.5">
        {visibleFilters.map((fp) => {
          const selected = activeFilter === fp.id;
          const thumbUrl = thumbs[fp.id];
          return (
            <button
              key={fp.id}
              type="button"
              disabled={disabled}
              title={`${fp.name}: ${fp.description}`}
              onClick={() => onSelect(fp.id)}
              className={`group flex flex-col overflow-hidden rounded-lg border text-left transition cursor-pointer ${
                selected
                  ? "border-indigo-500 bg-indigo-500/10 ring-1 ring-indigo-500"
                  : "border-zinc-200 bg-white hover:border-indigo-400 dark:border-zinc-800 dark:bg-zinc-900"
              }`}
            >
              {thumbUrl ? (
                <div className="aspect-[4/3] w-full overflow-hidden bg-zinc-200 dark:bg-zinc-800">
                  <img
                    src={thumbUrl}
                    alt={fp.name}
                    loading="lazy"
                    className="h-full w-full object-cover transition group-hover:scale-105"
                  />
                </div>
              ) : null}
              <span
                className={`truncate px-1.5 py-1 text-center text-[10px] font-semibold ${
                  selected
                    ? "text-indigo-600 dark:text-indigo-400"
                    : "text-zinc-700 dark:text-zinc-300"
                }`}
              >
                {fp.name}
              </span>
            </button>
          );
        })}
      </div>

      {/* Active Filter Description & Strength Slider */}
      {activeEntry && activeEntry.id !== "none" && (
        <div className="space-y-1.5 rounded-lg bg-indigo-500/10 px-2.5 py-2 text-[10px] leading-relaxed text-indigo-700 dark:text-indigo-300">
          <div>
            <strong>{activeEntry.name}:</strong> {activeEntry.description}
          </div>
          {onChangeIntensity && (
            <label className="flex items-center justify-between gap-2 pt-0.5 font-semibold">
              <span>Strength ({Math.round(intensity * 100)}%)</span>
              <input
                type="range"
                min={0}
                max={100}
                disabled={disabled}
                value={Math.round(intensity * 100)}
                onChange={(e) => onChangeIntensity(Number(e.target.value) / 100)}
                className="w-28 accent-indigo-600"
              />
            </label>
          )}
        </div>
      )}
    </div>
  );
}
