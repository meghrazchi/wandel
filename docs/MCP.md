# Wandel MCP Server Guide

Wandel includes a native, zero-bloat **Model Context Protocol (MCP)** server (`crates/wandel-mcp`) that works **completely headless** over `stdio` (no GUI or display required) and integrates directly with the Wandel Desktop UI.

---

## Running Headless

```bash
# Unrestricted local access (stdio)
wandel mcp

# Production sandbox: restrict all reads & writes to approved folders (repeatable)
wandel mcp --allowed-dir /path/to/workspace --allowed-dir /tmp/exports

# Local HTTP JSON-RPC transport (for Docker, n8n, scripts, or HTTP MCP clients)
wandel mcp --http 127.0.0.1:3847 --token my-secret-token --allowed-dir /path/to/workspace
```

### Local HTTP Endpoints (`--http`)

When started with `--http <addr>` (recommended: loopback `127.0.0.1:<port>`):
- **`GET /health`**: returns `{ "status": "ok", "serverName": "wandel-mcp", "version": "...", "transport": "http" }`.
- **`POST /mcp`**: accepts standard JSON-RPC 2.0 MCP requests (`initialize`, `tools/list`, `tools/call`, `resources/*`, `prompts/*`).
- **`--token <secret>`**: optional bearer auth requiring `Authorization: Bearer <secret>` on every `POST /mcp` call.

### Client Configuration (Antigravity, Claude Desktop, Cursor, Windsurf)

> **Best Practice (Never Opens the UI):** Always point your MCP client to the standalone headless `wandel` CLI binary using its **absolute path** (for example `/Users/<you>/.local/bin/wandel` on macOS/Linux, or `C:\Users\<you>\scoop\shims\wandel.exe` on Windows). Claude Desktop launches MCP servers with a minimal system `PATH`, and using the headless `wandel` CLI guarantees zero GUI window or Dock icon initialization while automatically discovering bundled/Homebrew `ffmpeg` & `ffprobe`.

```json
{
  "mcpServers": {
    "wandel": {
      "command": "/Users/YOUR_USERNAME/.local/bin/wandel",
      "args": ["mcp", "--allowed-dir", "/path/to/workspace"]
    }
  }
}
```

Install the standalone headless CLI in one command:
```bash
# macOS / Linux
curl -fsSL https://raw.githubusercontent.com/meghrazchi/wandel/main/packaging/install.sh | bash
```

> **Tip:** Open Wandel Desktop and click **MCP** in the top header (or press `⌘K -> Open MCP Server Integration`) to verify server health, auto-detect your absolute headless CLI path, pick a sandbox folder, and copy the exact JSON config for your system.

---

## Exposed Tools (11 Cohesive, Batch-First Tools)

| Tool | Read-Only | Purpose |
| :--- | :---: | :--- |
| `wandel_info` | Yes | Instant cached CPU cores, GPU encoders, FFmpeg status, sandbox roots, and supported formats. |
| `wandel_inspect` | Yes | Parallel inspection of files or folders (dimensions, duration, codecs, EXIF/GPS warnings, PDF page count). Thumbnails omitted by default to keep LLM context compact. |
| `wandel_convert` | No | Parallel batch converter for images, videos, audio, and PDFs. Supports `preset`, `to`, `quality`, resize, `autoTrim`, `autoLevels`, `filter`, `frameStyle`, `padBlur`, `lensDistortion`, `reflectionPercent`, `qrOverlay`, `lowerThird`, `audioWaveHex`, `subtitleKaraoke`, `progressBarHex`, `videoReframe`, `playbackMode`, `remux`, `denoiseAudio`, and `dryRun: true`. |
| `wandel_pdf_ops` | No | Pure-Rust PDF toolkit (`action`: `merge_images`, `concat`, `split`, `compress`, `rotate`, `reorder`, `organize`, `stamp`, `number`, `extract_images`, `scrub_metadata`, `search`, `to_long_image`, `scan_qr`, `diff`, `redact`, and more). |
| `wandel_image_tools` | No | Dev & creative image utilities (`action`: `icon_pack`, `contact_sheet`, `compare`, `diff`, `srcset`, `slice`, `sprite_sheet`, `palette`, `dedupe`, `qr`, `qr_scan`, `qr_batch`, `qr_sheet`, `data_url`). |
| `wandel_media_tools` | No | Video & audio utilities (`action`: `merge_videos`, `merge_audio`, `compare_videos`, `pip_video`, `video_grid`, `xfade_videos`, `title_card`, `preview_frame_fx`, `storyboard`, `extract_frames`, `waveform`, `slideshow`, `audiogram`, `split_segments`, `convert_subtitles`, `script_to_subtitles`). |
| `wandel_audio_tags` | No | Lossless Kid3-inspired single & bulk audio tag editor powered by `lofty` (`action`: `read`, `write`, `from_filename`, `rename_from_tags`, `extract_cover`, `strip`, `export_csv`, `import_csv`) with tri-state bulk editing, cover art, auto-numbering, and text case cleanup. |
| `wandel_image_meta` | No | Lossless single & bulk image metadata & IPTC AI provenance editor for JPEG, PNG, and WebP (`action`: `read`, `write`, `strip_gps`, `strip_all`, `export_csv`, `import_csv`, `auto_detect_ai`, `rename_from_meta`) with zero pixel re-encoding, XMP/IPTC `DigitalSourceType`, AI generator/model/prompt/seed fields, and PLUS AI training opt-out. |
| `wandel_video_meta` | No | Lossless single & bulk video container metadata, AI provenance & YouTube chapter marker editor for MP4, MOV, MKV, and WebM (`action`: `read`, `write`, `set_chapters`, `strip_all`, `export_csv`, `import_csv`) via FFmpeg `-c copy` with zero re-encoding. |
| `wandel_video_editor` | No | High-performance iMovie-style multi-track video editor & vast transition engine (`action`: `list_transitions`, `render_project`, `extract_clip_audio`) with 46 native FFmpeg `xfade` transitions (including Top 10 World-Class shelf), per-clip trim/crop/speed/color/Ken Burns, independent audio tracks, timed text overlays, and GPU hardware encoding. |
| `wandel_pipeline` | No | Multi-step composable pipeline executing dependent stages in one call with `"$prev"` and `"$step.N"` output piping. |

### Resources & Prompts
- **Resource:** `wandel://capabilities` (`application/json`)
- **Prompts:** `optimize-for-web`, `prepare-social-video`, `clean-pdf-for-sharing`

---

## Composable Pipeline Example (`wandel_pipeline` & `wandel pipeline`)

Save as `recipe.json` and run via `wandel pipeline recipe.json` (or pass directly to `wandel_pipeline` via MCP):

```json
{
  "steps": [
    {
      "tool": "wandel_convert",
      "arguments": {
        "inputs": ["./photos"],
        "to": "png",
        "autoTrim": true,
        "autoLevels": true,
        "textWatermark": "DRAFT",
        "tiledWatermark": true,
        "outputDir": "./processed"
      }
    },
    {
      "tool": "wandel_pdf_ops",
      "arguments": {
        "action": "merge_images",
        "inputs": "$prev",
        "output": "./proof_book.pdf",
        "pageFit": "a4"
      }
    },
    {
      "tool": "wandel_pdf_ops",
      "arguments": {
        "action": "number",
        "input": "$prev",
        "output": "./proof_book_final.pdf",
        "text": "Page {n} of {total}"
      }
    }
  ]
}
```
