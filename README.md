<div align="center">

# Wandel

### The Fast, Private, 100% Offline Image, Video, Audio & PDF Studio
**Desktop App · Headless CLI · AI Agent MCP Server**

[![CI](https://github.com/meghrazchi/wandel/actions/workflows/ci.yml/badge.svg)](https://github.com/meghrazchi/wandel/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/meghrazchi/wandel?color=4f46e5)](https://github.com/meghrazchi/wandel/releases/latest)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-4f46e5)
![Stack](https://img.shields.io/badge/stack-Rust%20%7C%20Tauri%20v2%20%7C%20React%2019-4f46e5)
![MCP](https://img.shields.io/badge/MCP-Claude%20%7C%20Codex%20%7C%20Antigravity-4f46e5)
![License](https://img.shields.io/badge/license-MIT-4f46e5)

Convert, compress, filter, mockup, and automate **Images, Videos, Audio, and PDFs** locally in seconds.
No cloud uploads. No subscriptions. No file-size caps. No watermarks.

[**Download Latest Release**](https://github.com/meghrazchi/wandel/releases/latest) · [**MCP Setup Guides**](#connect-wandel-mcp-to-ai-agents) · [**CLI Examples**](#quick-cli-examples) · [**Architecture**](docs/ARCHITECTURE.md)

</div>

---

Stop uploading confidential PDFs, client photos, and screen recordings to slow, ad-filled websites. **Wandel** puts a studio-grade media converter, a 22-filter photo lab, a pure-Rust PDF toolkit, a scriptable CLI, and a headless **Model Context Protocol (MCP)** server into one tiny, blazing-fast app for **macOS, Windows, and Linux**.

---

## Table of Contents

- [Why Creators, Developers & Teams Choose Wandel](#why-creators-developers--teams-choose-wandel)
- [What's New in Wandel v7.9.0](#whats-new-in-wandel-v790)
- [Feature Showcase](#feature-showcase)
  - [Photo Filters, Green Screen & Live Histogram](#photo-filters-green-screen--live-histogram)
  - [Batch Image Converter & Design Toolkit](#batch-image-converter--design-toolkit)
  - [GPU-Accelerated Video & Audio Studio](#gpu-accelerated-video--audio-studio)
  - [Pure-Rust Offline PDF Toolkit](#pure-rust-offline-pdf-toolkit)
  - [Desktop Workflow & Automation](#desktop-workflow--automation)
- [Download & Install](#download--install)
- [Connect Wandel MCP to AI Agents](#connect-wandel-mcp-to-ai-agents)
- [Quick CLI Examples](#quick-cli-examples)
- [Keyboard Shortcuts](#keyboard-shortcuts)
- [Documentation, Architecture & Specs](#documentation-architecture--specs)
- [Building from Source](#building-from-source)
- [License](#license)

---

## Why Creators, Developers & Teams Choose Wandel

| Benefit | How Wandel Delivers |
| :--- | :--- |
| **100% Private & Offline** | Every pixel, frame, audio track, and PDF page is processed locally on your device. Zero telemetry, zero accounts, zero cloud uploads. |
| **Blazing Parallel CPU + GPU Speed** | Powered by Rust `rayon` multi-core parallelism, SIMD image resizing, and automatic hardware video encoding (Apple VideoToolbox, NVIDIA NVENC, Intel QSV, AMD VAAPI). |
| **One Queue for Every Format** | Drop mixed folders of HEIC photos, 4K MOV clips, WAV podcasts, and scanned PDFs into one clean queue and click **Wandel**. |
| **Built for Developers & AI Agents** | Ships with a bundled headless `wandel` CLI and an 11-tool MCP server (`stdio` and Local HTTP) with 100% Rust engine parity, inline base64 support, and directory sandboxing. |
| **Non-Destructive by Default** | Converted files save right next to your originals with smart naming and rename templates unless you explicitly opt in to overwrite. |

---

## What's New in Wandel v7.9.0

- **Offline Text-to-Speech (TTS) & Voiceover Studio (`TtsStudioModal.tsx`, `tts_engine.rs`):** Synthesize natural speech 100% locally with **0 MB Instant Native OS Voices** (macOS `say`, Windows SAPI, Linux `espeak-ng`), **Kokoro-82M Studio HD (all 54 voices)**, or **Piper Multilingual Neural ONNX Voices**, featuring a searchable/filterable **Visual Voice Browser** with 1-click per-voice audition, Speaking Speed, Pitch Shift, EBU R128 Loudness Normalization (`-16 LUFS`), MP3/WAV/M4A/FLAC/OGG export, Wandel metadata branding, **PDF -> Audiobook**, calibrated `.srt` subtitles, and a permanently visible pinned Export bar.
- **Unified On-Demand AI Model Manager (TTS Voices & Local GGUF LLMs) with Live Progress & Configurable Source URL:** Download neural TTS voices (`wandel.meghrazchi.com/tts/...`) and quantized local GGUF LLMs (`wandel.meghrazchi.com/llm/...`) on demand with automatic Hugging Face/GitHub fallback, editable **Download Source URL** (UI / `WANDEL_MODELS_BASE_URL` / `--base-url`), **HTTP Range Pause/Resume**, real-time **percentage, MB/total, MB/s speed, ETA, stage, and SHA-256 verification** progress telemetry, and 1-click Delete. Once downloaded, everything runs 100% locally offline.
- **Direct Video Editor Voiceover + CLI & 12th MCP Tool (`wandel_tts`):** Click **`+ Voiceover (TTS)`** inside the Video Editor Studio to drop generated speech directly onto Audio Line `A2` at the playhead (with optional synced captions on Track `T1`), or automate via `wandel tts`, `wandel ai-models`, `wandel pdf-audiobook`, and `wandel_tts` MCP.

> See [**`CHANGELOG.md`**](CHANGELOG.md) for all version-by-version release notes (`v7.9.0`, `v7.8.0`, `v7.7.0`, `v7.6.0`, and earlier), or [**`docs/PLANS.md`**](docs/PLANS.md) for the complete milestone history from `v1.0.0`.

---

## Feature Showcase

### Photo Filters, Green Screen & Live Histogram

- **22 Ultra-Fast Parallel Filters:** Every filter runs in parallel across all CPU cores using pure Rust. Preview all 22 looks simultaneously on your selected image before converting.
- **Adjustable Filter Strength (`0%` to `100%`):** Dial back any look with pixel-accurate linear blending to match your exact aesthetic.
- **Green Screen Background Swap:** Combine Auto or custom-color solid background removal with a replacement background photo (`--replace-bg`).
- **Live Luminance Histogram:** Real-time 64-bin tonal distribution chart built into the Before/After split-view preview modal.
- **Color & Retouch Controls:** Auto-Levels, Duotone grading presets, brightness, contrast, saturation, sharpen, blur, pixelate, vignette, and privacy blur redaction boxes.

### Batch Image Converter & Design Toolkit

- **All Modern & Legacy Formats:** Convert between **PNG, JPG, WebP, AVIF, JPEG XL, HEIC, SVG, GIF, TIFF, BMP, and ICO**.
- **Single-Decode Multi-Format Fan-Out:** Export `WebP + AVIF + JPG` simultaneously from one decode pass, or compress to an exact target file size (`<= KB`).
- **Mockups & Screenshot Beautifier:** Add gradient padding, drop shadows, rounded corners, **macOS Light/Dark Browser Window** frames, **Polaroid** frames, and bottom caption bars.
- **Watermarking Made Easy:** Logo, text, and diagonal tiled watermarks with 9-point anchor alignment and live drag-to-place positioning.
- **Creator & Web Dev Utilities:**
  - **Social Media Kit (5 platforms)** in one click
  - **Labeled Contact Sheet Grids**, Vertical/Horizontal Stitcher, and Before/After Comparison Collages
  - **Visual Pixel Diff Highlighter** for UI/regression testing
  - **Pure-Rust Animated GIF Maker** & Frame Extractor
  - **Responsive `srcset` + HTML Generator**, Web LQIP placeholders, PWA/Favicon Icon Packs, Sprite Sheets + CSS, Grid Slicer, Color Palette Extractor, QR Code Generator, Base64 Data URLs, and **dHash Visual Duplicate Finder**

### GPU-Accelerated Video & Audio Studio

- **Broad Format Support:** Convert **MP4 (H.264 / H.265), WebM (VP9 / AV1), MOV, MKV, AVI, Animated GIF, Animated WebP**, and **MP3, AAC, OGG (Opus), WAV, FLAC**.
- **Instant Lossless Fast Remux (`-c copy`):** Switch containers (for example, MKV to MP4) in milliseconds with zero re-encoding.
- **Social Video Reframing:** Automatic `9:16`, `1:1`, and `4:5` blur-pad reframing for Reels, TikTok, and Shorts.
- **Timeline & Visual Edits:** Visual trim, Reverse & Boomerang loops, speed adjustment (`0.25x` to `4x`), subtitle burn-in, external audio track replacement, video watermarks, deinterlace, and sharpen.
- **Broadcast-Ready Audio Mastering & Lossless Tagging:** **Kid3-inspired Single & Bulk Lossless Audio Tag Editor** (`lofty` for ID3v2, FLAC, M4A, OGG, Opus, WAV, AIFF with cover art, auto-numbering, and Tag <-> Filename templates), **FFT Voice Denoise**, **EBU R128 loudness normalization**, dB gain, **auto-trim silence**, and smooth fade in/out.
- **Media Generators:** Merge videos or audio tracks, lossless segment splitter, 3x3 video storyboards, Poster Frame extractor, frame sequence export, audio waveform PNGs, photo slideshows, and Cover + Audio MP4 audiograms.

### Pure-Rust Offline PDF Toolkit

100% offline with zero external PDF dependencies (no Ghostscript, no Poppler, no Acrobat):

- **Visual Page Organizer:** Drag-and-drop page reordering, per-page rotation, duplication, and deletion.
- **Lossless PDF Auto-Crop Margins:** Automatically trim excess whitespace margins while keeping vector text sharp.
- **Smart Page Keywords:** Reorder or extract with `reverse`, `odd`, `even`, and custom ranges (`1-3, 7, 10-12`).
- **AI & Search Ready:** Export **PDF to Markdown (`.md`)** for AI/RAG pipelines, extract plain text (`.txt`), and run offline **PDF Text Search (`pdf-grep`)** across folders.
- **Scan Cleanup & Assembly:** **Lossless Blank Page Remover**, **Lossless Duplex PDF Interleaver**, **2-Up Side-by-Side PDF**, and **Dark-Mode PDF**.
- **Complete PDF Essentials:** Merge images to PDF, rasterize PDF pages to images, merge/split/compress PDFs, diagonal text stamps, page numbering, embedded image extraction, and lossless metadata editor & privacy scrubber.

### Desktop Workflow & Automation

- **Effortless Input:** Drag-and-drop files or entire folder trees, or paste screenshots directly from the clipboard (`⌘V` / `Ctrl+V`).
- **Composable Pipeline Runner:** Chain multi-step media transformations visually or via JSON.
- **Watch Folders & Menu Bar / System Tray Mode:** Auto-convert new files dropped into monitored folders in the background.
- **Smart Naming & Organization:** Rename templates with `{name}`, `{ext}`, `{date}`, and `{index}` chips plus live filename preview, folder-tree preservation, ZIP bundle export, and safe Trash originals.
- **Power-User Ergonomics:** Custom saved presets (with JSON import/export), Queue search & sort, History CSV export, Command Palette (`⌘K` / `Ctrl+K`), responsive narrow-window layout, and English & German UI.

---

## Download & Install

### Option 1: Desktop Installers (Includes Bundled Headless CLI)

Download the latest native installer from the [**Latest GitHub Release**](https://github.com/meghrazchi/wandel/releases/latest):

| Platform | Latest Installer | What's Included |
| :--- | :--- | :--- |
| **macOS (Apple Silicon: M1-M4)** | [**Download `.dmg` (Apple Silicon)**](https://github.com/meghrazchi/wandel/releases/latest) (`Wandel_*_aarch64.dmg`) | Desktop App + bundled `wandel-cli` + FFmpeg + VideoToolbox GPU |
| **macOS (Intel)** | [**Download `.dmg` (Intel)**](https://github.com/meghrazchi/wandel/releases/latest) (`Wandel_*_x64.dmg`) | Desktop App + bundled `wandel-cli` + FFmpeg + VideoToolbox GPU |
| **Windows (64-bit)** | [**Download `.exe` / `.msi`**](https://github.com/meghrazchi/wandel/releases/latest) (`Wandel_*_x64-setup.exe`) | Native NSIS / MSI installer + bundled `wandel-cli` + FFmpeg |
| **Linux (64-bit)** | [**Download `.AppImage` / `.deb` / `.rpm`**](https://github.com/meghrazchi/wandel/releases/latest) | Desktop App + bundled `wandel-cli` + FFmpeg sidecars |

#### macOS Quick Start
1. Open the `.dmg` and drag **Wandel** into **Applications**.
2. Launch **Wandel** once. Wandel automatically symlinks `~/.local/bin/wandel` to the bundled headless `wandel-cli` inside `Wandel.app`, so Terminal and AI MCP clients can run `wandel` immediately without ever opening a GUI window.
3. If testing an unsigned development build, clear Gatekeeper quarantine once in Terminal:
   ```bash
   xattr -cr /Applications/Wandel.app
   ```

#### Windows & Linux Quick Start
- **Windows:** Run the `.exe` or `.msi` installer. If SmartScreen prompts on first run, click **More info**, then **Run anyway**.
- **Linux:** For `.AppImage`, run `chmod +x Wandel_*.AppImage && ./Wandel_*.AppImage`. For `.deb` or `.rpm`, install with `sudo apt install ./Wandel_*.deb` or `sudo rpm -i Wandel_*.rpm`.

### Option 2: Standalone Headless CLI & MCP Server (Direct Latest Binaries)

Download the latest standalone headless `wandel` binary directly (no desktop UI required):

| Platform | Direct Download (Latest Release) |
| :--- | :--- |
| **macOS (Apple Silicon / arm64)** | [**`wandel-cli-macos-arm64.tar.gz`**](https://github.com/meghrazchi/wandel/releases/latest/download/wandel-cli-macos-arm64.tar.gz) |
| **macOS (Intel / x64)** | [**`wandel-cli-macos-x64.tar.gz`**](https://github.com/meghrazchi/wandel/releases/latest/download/wandel-cli-macos-x64.tar.gz) |
| **Linux (x64)** | [**`wandel-cli-linux-x64.tar.gz`**](https://github.com/meghrazchi/wandel/releases/latest/download/wandel-cli-linux-x64.tar.gz) |
| **Windows (x64)** | [**`wandel-cli-windows-x64.zip`**](https://github.com/meghrazchi/wandel/releases/latest/download/wandel-cli-windows-x64.zip) |

Or install automatically on macOS & Linux with the SHA-256 verified one-line script:

```bash
# macOS & Linux one-line installer (downloads latest release, SHA-256 verified)
curl -fsSL https://raw.githubusercontent.com/meghrazchi/wandel/main/packaging/install.sh | bash
```

Package manager manifests:
- **Homebrew Cask (macOS Desktop + CLI):** [packaging/homebrew/wandel.rb](packaging/homebrew/wandel.rb)
- **Scoop (Windows CLI & MCP):** [packaging/scoop/wandel.json](packaging/scoop/wandel.json)

---

## Connect Wandel MCP to AI Agents

Give **Claude, Codex, or Antigravity** local media superpowers. Wandel's MCP server runs strictly through the headless `wandel` CLI (never opens the Desktop UI), supports both local file paths and inline base64 chat attachments (`inputBase64` / `returnBase64`), and exposes **11 batch-first tools** with 100% Rust engine parity and `--allowed-dir` directory sandboxing.

| AI Agent / Client | Setup Guide | Transport |
| :--- | :--- | :--- |
| **Claude Code & Claude Desktop** | [**Claude Code & Claude Desktop Guide (`docs/mcp/claude-code.md`)**](docs/mcp/claude-code.md) | `stdio` (`claude mcp add` / `claude_desktop_config.json`) |
| **OpenAI Codex** | [**OpenAI Codex Guide (`docs/mcp/codex.md`)**](docs/mcp/codex.md) | `stdio` (`codex mcp add` / `config.toml`) or Local HTTP |
| **Google Antigravity** | [**Google Antigravity Guide (`docs/mcp/antigravity.md`)**](docs/mcp/antigravity.md) | `stdio` or Local HTTP (`mcp_config.json`) |
| **Full MCP Spec & Pipelines** | [**MCP Protocol & Pipeline Reference (`docs/MCP.md`)**](docs/MCP.md) | All 11 tools, `--allowed-dir` sandboxing, `wandel_pipeline` |

---

## Quick CLI Examples

```bash
# Export a folder of photos into WebP, AVIF, and JPG in one parallel pass
wandel convert ./photos --to webp --also avif,jpg --quality 82 --max-width 1920

# Apply Clarendon photo filter at 70% strength + macOS Dark Browser mockup frame
wandel convert shot.png --to png --filter clarendon --filter-strength 0.7 --frame-style browser_dark

# Green Screen: auto-remove solid background and composite onto a new backdrop
wandel convert portrait.png --to png --remove-bg auto --replace-bg studio_bg.jpg

# Create a labeled contact sheet grid from a folder of images
wandel grid ./renders/*.png -o sheet.png --cols 4 --labels

# Visual pixel diff between two UI screenshots
wandel diff before.png after.png -o diff.png --threshold 10

# Master podcast audio (EBU R128 loudness + silence trim + FFT voice denoise)
wandel convert episode.wav --to mp3 --normalize-audio --trim-silence --denoise-audio

# Lossless bulk audio tagging (Kid3 style: zero re-encoding, cover art, auto-numbering, filename templates)
wandel audio-tags-write ./album/*.mp3 --album "Neon Horizons" --artist "Nova Wave" --year 2026 --cover cover.jpg --auto-number
wandel audio-tags-from-name ./album/*.mp3 --pattern "{track} - {artist} - {title}"
wandel audio-rename-from-tags ./album/*.mp3 --pattern "{track:02} - {title}"

# Lossless single & bulk photo metadata + IPTC AI provenance tagging (zero pixel re-encoding)
wandel image-meta-write ./renders/*.png --creator "Studio" --digital-source trained_algorithmic_media --ai-generator "Flux" --ai-model "Flux.1-Dev" --allow-ai-training false --strip-gps
wandel image-meta-export ./renders/*.png -o photo_tags.csv && wandel image-meta-import photo_tags.csv
wandel image-auto-detect-ai ./sd_outputs/*.png

# Lossless video metadata, AI provenance & YouTube chapter markers (zero re-encoding)
wandel video-meta-write ./video.mp4 --title "Launch Keynote" --artist "Studio" --chapters-file chapters.txt

# Multi-track video editor & vast transition engine (Top 10 + 46 native transitions)
wandel video-transitions
wandel video-edit ./timeline.wandelproj.json -o final_cut.mp4

# Pure-Rust PDF tools: auto-crop margins, reverse pages, Markdown export, offline grep, bookmarks, visual diff & redaction
wandel pdf-set-bookmarks doc.pdf -o bookmarked.pdf --bookmark "1:Introduction" --bookmark "4:Chapter 1"
wandel pdf-bookmarks bookmarked.pdf
wandel pdf-crop scan.pdf -o cropped.pdf
wandel pdf-reorder book.pdf --pages reverse -o reversed.pdf
wandel pdf-md paper.pdf -o paper.md
wandel pdf-grep "invoice" ./docs/*.pdf
wandel pdf-diff v1.pdf v2.pdf -o diff.pdf
wandel pdf-redact contract.pdf -o redacted.pdf --box 0.1,0.2,0.5,0.08

# Start headless MCP server (stdio or local HTTP with bearer auth)
wandel mcp --allowed-dir ~/Documents/media
wandel mcp --http 127.0.0.1:3847 --token my-secret --allowed-dir ~/Documents/media
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `⌘ / Ctrl + Enter` | Start **Wandel** conversion |
| `⌘ / Ctrl + K` | Open Command Palette |
| `⌘ / Ctrl + V` | Paste image from clipboard |
| `?` | Show Shortcuts & About |
| `Esc` | Cancel conversion or close modal |

---

## Documentation, Architecture & Specs

- [**Architecture & Performance Guide (`docs/ARCHITECTURE.md`)**](docs/ARCHITECTURE.md): Workspace crate layout, `rayon` + SIMD + GPU pipeline design, pure-Rust PDF stack, and testing strategy.
- [**MCP Server & Pipeline Spec (`docs/MCP.md`)**](docs/MCP.md): Headless `stdio` and Local HTTP MCP specification, `--allowed-dir` sandboxing, 11-tool JSON schemas, and `wandel_pipeline` recipes.
- [**macOS Code Signing & Notarization (`docs/MACOS_SIGNING.md`)**](docs/MACOS_SIGNING.md): `.p12` export, Base64 `APPLE_CERTIFICATE` setup, local `.env` signed builds, and GitHub Actions secrets.
- [**Changelog (`CHANGELOG.md`)**](CHANGELOG.md): Full version-by-version release notes (`v7.7.0` and all previous releases).
- [**Roadmap & Version History (`docs/PLANS.md`)**](docs/PLANS.md): Complete milestone history from `v1.0.0` through `v7.7.0`.

---

## Building from Source

```bash
# 1. Stage local FFmpeg/FFprobe sidecars (macOS/Linux)
./scripts/fetch-ffmpeg.sh

# 2. Build & stage the bundled headless wandel-cli sidecar
npm run stage:cli

# 3. Install frontend dependencies & run tests
npm install
npm run test:coverage
npm run build

# 4. Run Rust lints & full workspace test suite
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 5. Launch Desktop app in dev mode or build production installer
npm run tauri dev
npm run tauri build
```

---

## License

MIT: free for personal and commercial use.
