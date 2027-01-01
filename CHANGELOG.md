# Changelog

All notable changes to **Wandel** are documented in this file.

---

## [v7.11.1] - 2027-01-01

### Fix iPhone 16 / iOS 18+ Spatial Audio (`apple_apac`) Video Conversion
- **Explicit Primary Stream Mapping (`video_engine.rs`, `video_editor.rs`):** Explicitly map `0:v:0` and `0:a:0?` (and `0:a:0` for audio extraction / timeline clips, skipping audio mapping for GIF and Animated WebP) so FFmpeg selects the standard stereo AAC audio stream instead of failing on undecodable 4-channel Apple Spatial Audio (`apple_apac`) tracks in `.MOV` recordings.

---

## [v7.11.0] - 2026-12-29

### Manual Transcript
- **Subtitle Quick-Editor:** The **Transcript** panel now has **Auto** and **Manual** modes. In Manual, play a video or audio file at `0.5x` to `1.25x`, skip 3 seconds back or forward, mark where a line starts, and press Enter to add what you typed as a timed cue. Also available from the Command Palette.

---

## [v7.10.0] - 2026-12-29

### Offline Auto Transcript
- **Speech to subtitles and text (`crates/wandel-core/src/transcribe_engine.rs`):** Transcribes any video or audio file with Whisper (Tiny, Base, Small) on the existing on-demand `sherpa-onnx` runtime. Voice detection gives every cue real start and end times. Supports automatic language detection, 18 selectable languages, translation to English, and cancellation.
- **AI Model Manager:** New *Speech to Text* category. Whisper files are checksum-verified and resumable, and share one voice-detection file.
- **Subtitle Quick-Editor:** New **Auto Transcript** panel. Edit the cues, save `.srt` / `.vtt`, or copy and save the plain text with optional timestamps. Also available from `Auto` in the video settings and from the Command Palette.
- **Video Editor:** New **Auto Captions** button transcribes the speech on the timeline onto Track `T1`, following each clip's trim, speed and position. Running it again replaces the earlier auto captions and keeps titles added by hand.
- **CLI & MCP:** Added `wandel transcribe <file> -o out.srt|.vtt|.txt` and the `transcribe` action on `wandel_tts`.

---

## [v7.9.0] - 2026-12-18

### Offline Text-to-Speech (TTS) Studio, Unified On-Demand AI Model Downloader (TTS + LLMs) & Video Editor Voiceover
- **Offline Text-to-Speech Engine (`crates/wandel-core/src/tts_engine.rs`):**
  - **Tier 1 (0 MB Instant):** Built-in Native OS voices on macOS (`say`), Windows (`System.Speech`), and Linux (`espeak-ng`).
  - **Tier 2 (On-Demand Neural Voices):** **Kokoro-82M Studio HD** (1 pack unlocking all **54 official multi-language speakers** via `sherpa-onnx` on-demand runtime at `wandel.meghrazchi.com/tts/kokoro/...`) + curated multilingual **Piper ONNX** voices (`en-US`, `en-GB`, `de-DE`, `fa-IR`, `fr-FR`, `es-ES` at `wandel.meghrazchi.com/tts/piper/...`), both with automatic Hugging Face/GitHub fallback.
  - FFmpeg mastering chain supporting Speaking Speed (`0.5x..2.0x`), Pitch Shift (`-6..+6` semitones), EBU R128 Loudness Normalization (`-16 LUFS`), MP3/WAV/M4A/FLAC/OGG output, Wandel metadata branding, calibrated `.srt` subtitle generation, and **PDF -> Audiobook** (`pdf_to_audiobook`).
- **Unified On-Demand AI Model Manager (TTS Voices & Local GGUF LLMs) with Real-Time Progress & Configurable Source URL:**
  - Supports downloading both Neural TTS Voices (`tts/...`) and quantized Local LLMs (`llm/gguf/...`: Qwen 2.5 3B, Gemma 3 4B, Phi-4 Mini 3.8B), plus live catalog refresh from `manifest.json` and configurable **Download Source URL** (in-app UI, `WANDEL_MODELS_BASE_URL` env var, CLI `--base-url`, MCP `baseUrl`).
  - Streams rich real-time download telemetry (`percent%`, `downloaded / total`, rolling `MB/s` speed, `ETA`, stage: `Connecting` / `Downloading` / `Verifying SHA-256` / `Extracting` / `Complete`, active mirror) with **HTTP Range Pause/Resume**, instant Cancel, SHA-256 verification, and 1-click Delete.
- **Desktop Studio, Video Editor, CLI & 12th MCP Tool:**
  - Added lazy-loaded `TtsStudioModal.tsx` accessible from the top header (**TTS / AI** button) and Command Palette (`⌘K`), featuring a searchable/filterable **Visual Voice Browser** with 1-click per-voice preview, a permanently pinned Export/Preview action bar, and responsive non-wrapping header controls.
  - Added **`+ Voiceover (TTS)`** directly inside `VideoEditorModal.tsx`, inserting synthesized narration onto Audio Line `A2` at the playhead with 80-bin waveform peaks and optional synced captions on Track `T1`.
  - Added `wandel tts`, `wandel tts-voices`, `wandel ai-models`, and `wandel pdf-audiobook` CLI subcommands, plus the 12th MCP tool `wandel_tts`.

---

## [v7.8.0] - 2026-12-15

### Video Editor Stability Hardening, Movable Dividers, Cursor-Centered Zoom & Video Preview Control Menu
- **Core Video Export Stability (`video_editor.rs`):**
  - Added pre-flight `validate_timeline_project` checking for empty projects, missing source files, and invalid trim ranges before FFmpeg launches.
  - Added stream-signature verification (`probe_stream_signature`) to `can_use_fast_copy` so mixed-resolution, mixed-codec, or mixed-audio-layout clips automatically use the full re-encode pipeline instead of failing concat.
  - Added automatic GPU -> CPU fallback in `render_timeline_project` whenever hardware encoding fails unexpectedly.
- **Pro Studio Workspace & Timeline UX (`VideoEditorModal.tsx`, `timelineUtils.ts`):**
  - Added 3 movable workspace dividers (Left Inspector width, Top-Right Preview width, and Horizontal Timeline height) with clamped drag limits and `localStorage` persistence.
  - Added cursor-centered `Cmd/Ctrl + Scroll Wheel` timeline zoom (`12..220 px/s`, `computeZoomScrollLeft`) with fine `0.5s/0.1s` ruler subdivisions and NaN/negative math guards.
  - Added a dedicated **Video Preview Control Menu** featuring playback speed (`0.5x`, `1x`, `1.5x`, `2x`), Loop mode, Jump Start / Prev Cut / Next Cut / Jump End transport buttons, `Fit`/`Fill` scaling, Rule of Thirds Grid, 9:16 Safe Zone, Track V2 & T1 visibility toggles, Master Preview Mute, and PNG Snapshot.
  - Added native OS Finder/Explorer drag-and-drop (`getCurrentWebview().onDragDropEvent`) into the Media Grid, glowing timeline lane drop-zones with timestamp lines, and a live floating audio drag badge (`A2 · 00:04.25`).
- **Playback, State & Recovery Hardening:**
  - Added `crossOrigin="anonymous"` on `<audio>` elements, full unmount cleanup (pausing all media and closing `AudioContext`), Lane Mute export sync, replay from `00:00` + audio-only playback, Undo/Redo `activeClipIdx` clamping, Media Grid hydration on `.wandelproj.json` load, and Auto-Save Draft Recovery (`Restore Draft` / `Dismiss`).

---

## [v7.7.0] - 2026-12-14

### 3-Panel Studio Workspace (Top-Right Preview + Middle Media Bin Grid), Dedicated Multi-Lane Audio & Full Shortcuts
- **3-Panel Video Editor Layout (`VideoEditorModal.tsx`):**
  - Repositioned the **Live Preview Monitor** to the **Top-Right**, placed a filterable/searchable **Media Bin Content Grid** (`All`, `Videos`, `Photos`, `Audio`) in the **Middle** (`+ Import Media`, one-click `+V1`/`+V2`/`+Audio`, and direct drag-and-drop onto any timeline lane), and moved the **Context Inspector** to the **Left**.
- **Dedicated Extracted Audio Line (`A1*`) & Multi-Lane Audio Drag-and-Drop (`laneIndex`):**
  - Extracted video audio now lives on its own dedicated **`A1*` (Extracted)** lane while music, voiceovers, and SFX stack cleanly across explicit user-controlled lanes **`A2`, `A3`, ...** (`+ Audio Line`), persisted in `.wandelproj.json`.
  - Full **2D Audio Drag-and-Drop**: drag any audio strip left/right to move forward or backward in time, and drag up/down across lanes to move onto another line or drop onto the same line.
  - Added per-lane **Mute (`M`)** buttons, **Match Video Start**, **Match Video Length**, and **Snap to Playhead** controls in the Audio Inspector & Right-Click Menu.
- **Universal Video/Audio Trim & Complete Keyboard Shortcuts (`?`):**
  - Added transport **Trim In (`[`)**, **Trim Out (`]`)**, and **Split (`S`)** buttons applying dynamically to whichever Video clip or Audio strip is selected.
  - Added full keyboard shortcuts (`Alt+Left/Right` audio nudge, `Alt+Up/Down` lane move, `M` mute, `+/-` timeline zoom, `Cmd/Ctrl+D` duplicate audio/video, `?` shortcuts overlay) plus an in-editor **Keyboard Shortcuts Cheatsheet Overlay**.

---

## [v7.6.0] - 2026-12-13

### Wandel Name & Copyright Branding + Arbitrary Custom Metadata Tags Across Image, Video & Audio
- **Automatic Export Branding (`MediaBrandingSettings`):**
  - Video Editor Studio (`Wandel ©` toggle, enabled by default) and Batch Converter (`Settings -> Branding, Copyright & Custom Tags`) automatically stamp Creator (`Wandel`), Copyright (`© Wandel`), Credit (`Created with Wandel`), Encoder (`Wandel`), and user-defined custom tags onto exported videos, images, and audio.
- **Custom Key-Value Metadata Tags Everywhere (`CustomMetadataTag`):**
  - **Images (`image_meta.rs`):** Lossless `<wandel:CustomTag key="...">value</wandel:CustomTag>` XMP read/write on JPEG, PNG, and WebP alongside standard LinkedIn/social-readable `xmp:CreatorTool`, `photoshop:Credit`, `dc:rights`, `dc:creator`, and `Iptc4xmpExt:DigitalSourceType`.
  - **Videos (`video_meta.rs`, `video_editor.rs`, `video_engine.rs`):** Lossless custom key-value container tags on MP4/MOV/MKV/WebM via `-movflags +faststart+use_metadata_tags`.
  - **Audio (`audio_tags.rs`):** Added `copyright`, `encoded_by`, and native custom key-value tags (`TXXX` / MP4 freeform / Vorbis) across MP3, M4A, FLAC, OGG, and Opus.
- **Desktop UI, CLI & MCP Parity:**
  - Added reusable `<CustomTagsEditor>` + 1-click **"Stamp Wandel Branding"** presets in `ImageMetaEditorModal`, `VideoMetaEditorModal`, `AudioTagEditorModal`, and `SettingsPanel`.
  - Added repeatable `--custom-tag key=value` (plus `--copyright` / `--encoded-by` for audio) in `wandel-cli` and `customTags` support across `wandel_image_meta`, `wandel_video_meta`, and `wandel_audio_tags` MCP tools.

---

## [v7.5.0] - 2026-12-13

### Full-Control Video & Audio Line Studio, Live 5-Band Voice Equalizer, On-Strip Fade/Volume Handles & Combine Audio
- **Smooth Back-and-Forth Scrubbing & Right-Click Timeline Editing:**
  - Fixed `<video>` seek-snapback during rapid scrubbing (`pendingSeekRef` + `onSeeked`), suppressed accidental post-drag seek clicks (`didDragRef`), made the red Playhead Cursor directly draggable, and added 60fps `requestAnimationFrame` playback sync with `J`/`K`/`L` shuttle and `Left`/`Right` frame stepping.
  - Added full **Right-Click Timeline Context Menu** for V1 clips, Audio strips, V2 overlays, and T1 titles: **Split at Cursor (`S`)**, **Trim Start to Cursor (`[`/`I`)**, **Trim End to Cursor (`]`/`O`)**, **Extract Audio in Timeline (`D`)**, **Insert Freeze Frame (`F`)**, **Mute/Unmute**, **Duplicate (`⌘D`)**, and **Delete**.
  - Added **Drag-to-Reorder** clips directly along the Video Line (`V1`) and **Extract All Audio** for multi-video projects.
- **Simultaneous Multi-Track Audio, Stacked Lanes & Combine Audio (`combine_audio_tracks_cached`):**
  - Synchronized all overlapping audio tracks (V1 + all A1..An strips + unmuted V2 B-Roll) inside the user play gesture so every audio plays simultaneously in lockstep across stacked `A1`, `A2`, ... lanes (`assignAudioLanes`).
  - Added `Shift/Cmd+Click` multi-select and one-click **Combine Selected / All Audio** (`combine_audio_tracks_inline`) to mix multiple audio strips (preserving offsets, trims, volumes, fades, and EQ) into one unified strip on `A1`.
  - Fixed full-length (`trim_out_secs == 0`) audio `afade=t=out` export and added per-strip `muted` export support + live `M` (Mute) / `S` (Solo) pills.
- **Live 5-Band Voice Equalizer & Interactive On-Strip Controls:**
  - Upgraded Audio Line strips with symmetric center-line **Voice Equalizer bars**, draggable top-left/top-right **Fade-In / Fade-Out handles + SVG fade ramps**, and a draggable horizontal **Volume Line**.
  - Added live Web Audio API **32-bar Voice Equalizer Spectrum** + **5-Band EQ** (`80 Hz`, `250 Hz`, `1 kHz`, `4 kHz`, `12 kHz`, 6 presets) exported 1:1 via FFmpeg `equalizer`.

---

## [v7.4.0] - 2026-12-12

### Complete Multi-Track Video Editor Studio (Track V2 B-Roll/PiP, Styled Track T1 Titles, Freeze Frame, Reverse & Auto-Ducking)
- **Track V2 (B-Roll, Picture-in-Picture & Logo Overlays):**
  - Added `TimelineMediaOverlay` (`image` or `video`) on `TimelineProject.media_overlays` with normalized `x`/`y`, `scalePercent`, `opacity`, and `muted` controls.
  - Dedicated **Track V2** lane above V1 with direct-drag slide & edge trimming, live monitor overlay preview, corner & fullscreen B-Roll presets, and full V2 Inspector.
- **First-Class Track T1 (Styled Titles, Captions & Lower-Thirds):**
  - Added pure-Rust `resvg` renderer `render_styled_overlay_png` supporting `bottom`, `top`, `center`, and `lower_third` placements, custom font size, foreground/pill colors, and opacity.
  - Upgraded Track T1 strips with direct-drag move & left/right edge trim handles and a full Title Inspector.
- **Clip & Audio Completeness:**
  - **Freeze Frame at Playhead (`F`):** Instant PNG frame capture (`capture_freeze_frame_cached` / `capture_freeze_frame_inline`) inserting a 2.5s still hold clip on Track V1.
  - **Duplicate Clip (`⌘D`):** One-click clone of any selected clip on Track V1.
  - **Reverse Clip (`reverse: bool`):** Full video (`reverse`) + audio (`areverse`) reversal with `REV` timeline badge.
  - **Transform Controls:** Direct **Rotate 90°**, **Flip H**, and **Flip V** buttons in the Clip Inspector.
  - **Auto-Duck Music Under Speech (`duckUnderVideo: bool`):** Automatic FFmpeg `sidechaincompress` ducking on export plus live audio fade & speech-ducking gain preview (`computeAudioTrackLiveGain`) in the monitor.
- **Live Monitor & Timeline Ergonomics:**
  - **Magnetic Snapping (`snapTimelineTime`):** Toggleable `Snap` button snapping drags to the playhead and clip boundaries.
  - **Live Transition Style Preview, 9:16 Safe-Zone Guide & Snapshot (.png):** Style-aware transition cut previews, Reels/TikTok/Shorts safe-zone overlay toggle, and one-click current-frame PNG capture.

---

## [v7.3.0] - 2026-12-12

### Precision Multi-Track Timeline, Inline Detach Audio, Scrubber Cursor & Direct-Drag Crop Studio
- **Zero-Dialog Inline Detach Audio & Real Waveform Bars (`detach_clip_audio_cached`, `extract_audio_peaks`):**
  - Press `D` or click **Detach Audio** on any video clip to immediately extract its audio into Wandel's cache, compute 80 real RMS amplitude peak bars, mute the source clip, and drop a linked green audio waveform strip directly onto Track A1.
  - Deleting a detached strip automatically restores the source clip's audio.
- **Calibrated Time Bar, Playhead Cursor & Continuous Small-Video Filmstrips (`src/timelineUtils.ts`, `VideoEditorModal.tsx`):**
  - Proportional time-scaled timeline (`20..120 px/s` zoom slider + **Fit** button) with calibrated Time Ruler ticks, full-height draggable red Playhead Cursor + floating timecode badge (`00:12.45`), and live Hover Skimmer.
  - Continuous 10-frame small-video filmstrip tiling across every clip on Track V1.
  - Direct-drag left/right edge trim handles on BOTH Track V1 video clips and Track A1 audio clips, plus direct-drag horizontal sliding on Track A1 audio clips and Playhead Split (`S`) for both video and audio.
- **Flexible Direct-Drag Crop Studio:**
  - 3 modes directly on the live monitor: **Fit**, **Crop to Fill** (full `CropToolbar` + `InteractiveCropOverlay` aspect locks, composition guides, exact pixel inputs, and arrow nudging), and **Ken Burns** (custom dragged green Start & red End crop boxes with Swap, rendered smoothly on both photos and videos).
- **Complete Editor Ergonomics:** Full **Undo / Redo** (`⌘Z` / `⌘⇧Z`), **Save & Open `.wandelproj.json`**, and keyboard shortcuts (`Space`, `S`, `D`, `C`, `Left/Right`).

---

## [v7.2.0] - 2026-12-12

### High-Performance Multi-Track Video Editor Studio & Vast Transition Engine
- **Multi-Track Video Editor Engine (`crates/wandel-core/src/video_editor.rs`):**
  - Combine multiple video clips, still photos (with Ken Burns motion: `zoom_in`, `zoom_out`, `pan_left`, `pan_right`), and title cards on a visual timeline.
  - **Featured Top 10 World-Class Transitions** (`Cross Dissolve`, `Dip to Black`, `Dip to White`, `Smooth Push Left`, `Smooth Push Right`, `Cinema Zoom In`, `Blur Dissolve`, `Iris Circle Open`, `Radial Clock Wipe`, `Diagonal Slash`) plus **46 native FFmpeg `xfade` transitions** across 6 categories (`list_video_transitions`).
  - **One-Click Extract Sound to Audio Track (`extract_clip_audio`):** Detaches audio from any video clip to `.m4a` onto Track A1 and mutes the source clip so video and sound can be trimmed, shifted, and faded completely independently.
  - Per-clip Trim In/Out, Split at Playhead, Visual Crop (`InteractiveCropOverlay`), Speed (`0.25x..4x`), Volume/Mute, Color Look, Brightness/Contrast/Saturation, Vignette, and Timed Text Overlays (Track T1).
  - Zero-re-encode fast-copy concat path for clean cuts, parallel `rayon` asset prep, single-pass FFmpeg `filter_complex` DAG, automatic GPU hardware encoding (Apple VideoToolbox, NVIDIA NVENC, Intel QSV, AMD AMF), live progress streaming, and instant cancellation.
- **Desktop UI (`VideoEditorModal.tsx`):** Permanent top-header **Editor** button, Command Palette (`⌘K`), and Batch Tools entry, featuring continuous live multi-clip preview, synchronized Track A1 audio preview, filmstrip timeline cards, Top 10 + 46 searchable transition picker with **Apply All** and **Mix**, and `1080p` / `4K` / `9:16` / `1:1` / `4:5` export presets.
- **CLI & MCP Parity:** `wandel video-transitions`, `wandel video-edit <project.json> -o out.mp4`, and 11th MCP tool `wandel_video_editor` (`list_transitions`, `render_project`, `extract_clip_audio`).

---

## [v7.1.0] - 2026-12-12

### Real-Time 60fps Video & Audio FX Preview Studio
- **Live 60fps Video FX Preview (`VideoPreviewModal.tsx`, `src/videoFilterPreview.ts`):**
  - GPU-composited real-time CSS filter & transform chain synced to `VideoSettings` while playing (`colorFilter`, `brightness`, `contrast`, `saturation`, `videoGamma`, `videoHueDeg`, `videoTemperature`, `videoGrayscale`, `videoNoir`, `videoNegate`, `videoBlur`, `videoVignette`, `cinemaBars`, `rotate`, `flip`, and `speed`).
  - Interactive **Live FX** drawer inside `VideoPreviewModal` auto-synced to Video Settings.
  - Real-time **Split A/B** Before/After comparison wipe while playing.
  - One-click **Exact Frame** FFmpeg single-frame verifier (`preview_video_frame_fx` across Core, CLI `wandel video-frame-preview`, MCP `wandel_media_tools` action `preview_frame_fx`, and Tauri).
- **Real-Time Web Audio FX Preview (`AudioPreviewModal.tsx`):**
  - Live Web Audio API mastering chain (EQ presets, gain, 80 Hz rumble cut, compressor, muffle, speed) with a 60fps 48-bar live frequency spectrum visualizer (`AnalyserNode`) and **Dry (Bypassed) / Live FX On** A/B toggle.

---

## [v7.0.0] - 2026-12-11

### Lossless Video Metadata & Chapters Studio, PNG AI Prompt Auto-Detect, Cinema Filters & PDF Bookmarks
- **Lossless Video Metadata & Chapters Studio (`video_meta.rs`, `VideoMetaEditorModal.tsx`):**
  - Completes the lossless Audio / Photo / Video metadata trifecta across MP4, MOV, MKV, and WebM via `ffprobe` + `ffmpeg -c copy` + `FFMETADATA1` (zero re-encoding).
  - Tri-state bulk editing, AI provenance tags, YouTube timestamp chapter parsing/embedding (`00:00 Intro`), full strip, CSV Export/Import, CLI (`video-meta-read|write|export|import`), and 10th MCP tool (`wandel_video_meta`).
- **Photo Metadata Studio Pro (`image_meta.rs`):**
  - Pure-Rust **Auto-Detect PNG AI Prompt** (`tEXt` chunks from Stable Diffusion / A1111 / ComfyUI / Midjourney -> standardized IPTC XMP) and batch **Rename from Meta** (`{date}_{creator}_{title}`).
- **Cinema Photo Filters & PDF Bookmarks:**
  - Pure-Rust Black **Pro-Mist Diffusion** (`--mist`) & **Adaptive Detail Enhance** (`--detail-enhance`) filters.
  - Lossless PDF Bookmarks (Outline / TOC) extractor & writer (`wandel pdf-bookmarks`, `wandel pdf-set-bookmarks`, MCP `extract_bookmarks` / `set_bookmarks`, Desktop UI).

---

## [v6.9.0] - 2026-12-11

### Single & Bulk Lossless Photo Metadata & AI Provenance Tag Editor Studio
- Pure-Rust zero-pixel-re-encode container readers & writers (`image_meta.rs`) for JPEG (`APP1`), PNG (`iTXt`/`eXIf`), and WebP (`RIFF XMP`/`VP8X`).
- Full IPTC `DigitalSourceType` AI-Generated Content disclosure (`trainedAlgorithmicMedia`, `compositeWithTrainedAlgorithmicMedia`, `digitalCapture`, `digitalArt`), PLUS `DataMining` AI training opt-out, AI generator/model/prompt/seed fields, GPS-only strip, full strip, and CSV Export/Import.
- CLI (`image-meta-read|write|export|import`), 9th MCP tool (`wandel_image_meta`), and Desktop `ImageMetaEditorModal` (permanent top-header **Photo Meta** button).

---

## [v6.8.0] - 2026-12-11

### Audio Tag Studio Pro, Intro/Outro Title Cards, Highlight Bloom / 3D Tilt & PDF Link Extractor
- Permanent top-header **Tags** button, Command Palette entry, in-modal Add Files, and CSV spreadsheet Export/Import for audio tags (`audio-tags-export|import`, MCP `export_csv|import_csv`).
- Fade-In/Out Intro & Outro Title Card MP4 generator (`create_title_card_video`, `wandel video-title-card`, MCP `title_card`).
- Pure-Rust Cinematic Highlight Bloom (`--bloom`) & 3D Perspective Tilt (`--perspective-tilt`).
- Offline PDF Link & URL Extractor (`extract_pdf_links`, `wandel pdf-links`, MCP `extract_links`).

---

## [v6.7.0] - 2026-12-10

### Engine & UI Performance Overhaul
- Shared single-parse `HayroPdf` + per-thread `RenderCache` via Rayon `map_init` across all 15 parallel PDF pipelines.
- Zero-temp-PNG in-memory JPEG PDF assembly in `compare_pdfs` and `redact_pdf_boxes`.
- 30x faster downscaled `pad_blur`, corner-only rounded corners, parallel gradient fills, deduplicated parallel FFmpeg probing, `requestAnimationFrame` progress coalescing, and `React.lazy` code-split modals.

---

## [v6.6.0] - 2026-12-10

### Kid3-Inspired Single & Bulk Lossless Audio Tag Editor Studio
- Pure-Rust zero-re-encode audio tagger powered by `lofty` for MP3 (ID3v1/ID3v2), FLAC, M4A/MP4, OGG, Opus, WAV, and AIFF.
- Tri-state bulk editing (`Keep`/`Set`/`Clear` with `<Multiple Values>`), album cover embedding/extraction, sequential Auto-Numbering (`1..N`), text case cleanup, bidirectional **Tag <-> Filename** templates with live dry-run preview, CLI (`audio-tags-read|write|from-name`, `audio-rename-from-tags`), `wandel_audio_tags` MCP tool, and `AudioTagEditorModal`.

---

## [v5.6.0 - v6.5.0] - Creator Video, Subtitle, QR & PDF Power Suites
- **v6.5.0:** Smooth `xfade`/`acrossfade` Video Merger, Broadcast Lower-Third Title Cards, Blurred-Background Aspect Pad (`--pad-blur`), 35mm Film Strip frame, and Irreversible Offline PDF Redaction (`pdf-redact`).
- **v6.4.0:** Live Reactive Audio Waveform video overlay (`--audio-wave`), 2x2 Multi-Cam Video Grid (`video-grid`), Radial Lens Distortion & Glossy Reflection, and Offline Multi-Page Visual PDF Diff (`pdf-diff`).
- **v6.3.0:** Corner Scannable QR Overlays on Images & Videos, Picture-in-Picture (PiP) Video Compositor (`video-pip`), Auto White Balance, 35mm Light Leak, and Multi-Page Offline PDF QR Scanner (`pdf-qr-scan`).
- **v6.2.0:** Printable A4 QR Sticker Sheet PDFs (`qr-sheet`), Before/After Video Comparison (`video-compare`), CRT Scanlines & RGB Channel Swap, and PDF to Single Long Scrolling Image (`pdf-long-image`).
- **v6.1.0:** Pro Offline QR Code Studio (styled modules/eyes, gradients, brand logos, CTA frames, 6 smart templates, offline decoder `qr-scan`, and parallel batch CSV-to-QR `qr-batch`).
- **v5.6.0 - v6.0.0:** Pure-Rust Instagram Reels & TikTok Subtitle Studio (zero-`libass` `resvg` cue renderer, Karaoke word highlighting, live playback preview, `.srt`/`.vtt` quick-editor, Script-to-SRT generator, viral progress bar, background music mixer, and PDF cover page / chunk splitter / 4-Up / blank-page inserter).

---

For the complete milestone log back to `v1.0.0`, see [docs/PLANS.md](docs/PLANS.md).
