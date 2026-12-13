import { Plus, Tag, Trash2 } from "lucide-react";
import { CustomMetadataTag } from "../types";

interface CustomTagsEditorProps {
  tags: CustomMetadataTag[];
  onChange: (next: CustomMetadataTag[]) => void;
  title?: string;
  compact?: boolean;
}

export function CustomTagsEditor({
  tags,
  onChange,
  title = "Custom Metadata Tags (Key = Value)",
  compact = false,
}: CustomTagsEditorProps) {
  const addRow = () => {
    onChange([...tags, { key: "", value: "" }]);
  };

  const updateRow = (idx: number, field: "key" | "value", val: string) => {
    onChange(tags.map((t, i) => (i === idx ? { ...t, [field]: val } : t)));
  };

  const removeRow = (idx: number) => {
    onChange(tags.filter((_, i) => i !== idx));
  };

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between">
        <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-zinc-300">
          <Tag className="h-3 w-3 text-indigo-400" />
          {title}
        </span>
        <button
          type="button"
          onClick={addRow}
          className="inline-flex items-center gap-1 rounded-md border border-indigo-500/40 bg-indigo-500/15 px-2 py-0.5 text-[10px] font-medium text-indigo-300 hover:bg-indigo-500/25 cursor-pointer"
        >
          <Plus className="h-3 w-3" />
          Add Tag
        </button>
      </div>
      {tags.length === 0 ? (
        <p className="text-[10px] text-zinc-500">
          No custom tags yet. Click &ldquo;Add Tag&rdquo; to embed custom key/value metadata (e.g. brand, project, license).
        </p>
      ) : (
        <div className="space-y-1">
          {tags.map((tag, idx) => (
            <div key={idx} className="flex items-center gap-1.5">
              <input
                type="text"
                value={tag.key}
                onChange={(e) => updateRow(idx, "key", e.target.value)}
                placeholder="Key (e.g. brand)"
                className={`w-2/5 rounded-md border border-zinc-700 bg-zinc-900 px-2 text-zinc-100 placeholder:text-zinc-500 ${
                  compact ? "py-1 text-[11px]" : "py-1.5 text-xs"
                }`}
              />
              <input
                type="text"
                value={tag.value}
                onChange={(e) => updateRow(idx, "value", e.target.value)}
                placeholder="Value (e.g. Wandel)"
                className={`flex-1 rounded-md border border-zinc-700 bg-zinc-900 px-2 text-zinc-100 placeholder:text-zinc-500 ${
                  compact ? "py-1 text-[11px]" : "py-1.5 text-xs"
                }`}
              />
              <button
                type="button"
                onClick={() => removeRow(idx)}
                title="Remove custom tag"
                className="rounded p-1 text-zinc-500 hover:bg-red-500/15 hover:text-red-400 cursor-pointer"
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
