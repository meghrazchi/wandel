//! Offline auto transcript: Whisper speech recognition through the on-demand `sherpa-onnx` runtime.
//!
//! Audio is decoded to 16 kHz mono by FFmpeg, split into utterances by a voice-activity model and
//! recognised one utterance at a time, so every cue carries real start/end times.

use crate::error::{Result, WandelError};
use crate::image_engine::{save_subtitle_file, SubtitleCue};
use crate::tts_engine::{
    ai_models_dir, find_sherpa_binary, list_ai_models, AiModelCategory, AiModelFileSpec,
    AiModelSpec,
};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// Tool of the shared `sherpa-onnx` runtime that runs voice detection plus recognition.
pub(crate) const ASR_TOOL: &str = "sherpa-onnx-vad-with-offline-asr";
/// Voice-activity model shared by all Whisper sizes. Newer Silero releases are rejected by the
/// pinned v1.11.4 runtime, so this is fixed to v5.
pub(crate) const VAD_FILE: &str = "silero_vad_v5.onnx";
const VAD_SIZE: u64 = 2_313_101;
const TOKENS_SIZE: u64 = 816_730;
/// The runtime drops speech that is still open at the end of the file; trailing silence closes it.
const TAIL_SILENCE_SECS: f64 = 1.5;

/// Spoken languages offered in the UI (`code`, `name`). An empty code means automatic detection.
pub const WHISPER_LANGUAGES: &[(&str, &str)] = &[
    ("", "Auto-detect"),
    ("en", "English"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("sv", "Swedish"),
    ("pl", "Polish"),
    ("tr", "Turkish"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("fa", "Persian"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TranscribeOptions {
    /// Whisper model id (`whisper-tiny`, `whisper-base`, `whisper-small`); best installed one if empty.
    pub model_id: Option<String>,
    /// ISO language code of the speech, or empty for automatic detection.
    pub language: Option<String>,
    /// Translate the speech to English instead of transcribing it.
    pub translate_to_english: bool,
    /// Start of the range to transcribe (seconds in the source).
    pub start_secs: f64,
    /// End of the range to transcribe (seconds in the source); whole file if empty.
    pub end_secs: Option<f64>,
    /// Longest cue in characters.
    pub max_chars: usize,
}

impl Default for TranscribeOptions {
    fn default() -> Self {
        Self {
            model_id: None,
            language: None,
            translate_to_english: false,
            start_secs: 0.0,
            end_secs: None,
            max_chars: 84,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeProgress {
    /// `preparing`, `transcribing` or `complete`.
    pub stage: String,
    pub percent: f64,
    /// Text recognised in the latest utterance.
    pub latest_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptResult {
    /// Timed cues in seconds of the source file. Empty when no speech was found.
    pub cues: Vec<SubtitleCue>,
    pub text: String,
    pub duration_secs: f64,
    pub model_used: String,
}

fn whisper_spec(
    base: &str,
    size: &str,
    label: &str,
    description: &str,
    encoder: (u64, &str),
    decoder: (u64, &str),
) -> AiModelSpec {
    let file = |name: String, size_bytes: u64, sha: &str| AiModelFileSpec {
        primary_url: format!("{base}/stt/whisper/{name}"),
        fallback_url: Some(format!(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-{size}/resolve/main/{name}"
        )),
        file_name: name,
        sha256: Some(sha.to_string()),
        size_bytes,
    };
    let vad = AiModelFileSpec {
        file_name: VAD_FILE.to_string(),
        primary_url: format!("{base}/stt/whisper/{VAD_FILE}"),
        fallback_url: Some(format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{VAD_FILE}"
        )),
        sha256: Some("6b99cbfd39246b6706f98ec13c7c50c6b299181f2474fa05cbc8046acc274396".into()),
        size_bytes: VAD_SIZE,
    };
    AiModelSpec {
        id: format!("whisper-{size}"),
        name: format!("Whisper {label}"),
        category: AiModelCategory::Stt,
        mode: "whisper".to_string(),
        language: "Multilingual".to_string(),
        quality: label.to_string(),
        description: description.to_string(),
        total_size_bytes: encoder.0 + decoder.0 + TOKENS_SIZE + VAD_SIZE,
        files: vec![
            file(format!("{size}-encoder.int8.onnx"), encoder.0, encoder.1),
            file(format!("{size}-decoder.int8.onnx"), decoder.0, decoder.1),
            file(
                format!("{size}-tokens.txt"),
                TOKENS_SIZE,
                "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
            ),
            vad,
        ],
    }
}

pub(crate) fn whisper_model_specs(base: &str) -> Vec<AiModelSpec> {
    vec![
        whisper_spec(
            base,
            "tiny",
            "Tiny (Fast)",
            "Fastest auto transcript for clear speech and quick drafts.",
            (
                12_937_772,
                "d24fb083ae3b1041fc24e97971d60e280c9342201fbb67b0ab428a8b4a51a434",
            ),
            (
                89_855_401,
                "d2fece8dd42771f1df975c6c0445770d0c292bf7547c2cae04a6c0cc57540925",
            ),
        ),
        whisper_spec(
            base,
            "base",
            "Base (Balanced)",
            "Recommended balance of speed and accuracy for captions.",
            (
                29_120_534,
                "0b8fb1304b6109976038efff5ace81720e00386f3ff6b54ee8c75291ca0a1e11",
            ),
            (
                130_672_026,
                "9759d217388a01b3a4c7c15533201067b48ae819c4daafc8624e64b9409dc02d",
            ),
        ),
        whisper_spec(
            base,
            "small",
            "Small (Accurate)",
            "Most accurate, best for accents and non-English speech. Slower.",
            (
                112_442_483,
                "4cbe7b22fa9026b843b60a68640c747de05bafb1a11b57edc0e66c232d9f33a9",
            ),
            (
                262_226_114,
                "acad50b5c782696e91b55914cc5ab4f756f1532f76e22aa6fc615f39fb69a8ee",
            ),
        ),
    ]
}

/// Picks the requested model, or the most accurate installed one.
fn resolve_model_size(requested: Option<&str>) -> Result<String> {
    let installed: Vec<String> = list_ai_models(Some(AiModelCategory::Stt), false)
        .into_iter()
        .filter(|m| m.installed)
        .map(|m| m.spec.id)
        .collect();
    let id = match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => installed.iter().find(|m| *m == id).cloned(),
        None => ["whisper-small", "whisper-base", "whisper-tiny"]
            .iter()
            .find(|id| installed.iter().any(|m| m == *id))
            .map(|id| id.to_string()),
    };
    id.map(|id| id.trim_start_matches("whisper-").to_string())
        .ok_or_else(|| {
            WandelError::InvalidSettings(format!(
                "Speech model '{}' is not downloaded yet. Download it first.",
                requested.unwrap_or("whisper-base")
            ))
        })
}

/// Parses a runtime result line such as `0.102 -- 3.500:  Hello there.`
fn parse_segment_line(line: &str) -> Option<(f64, f64, String)> {
    let (start, rest) = line.split_once(" -- ")?;
    let (end, text) = rest.split_once(':')?;
    let start = start.trim().parse::<f64>().ok()?;
    let end = end.trim().parse::<f64>().ok()?;
    (end >= start).then(|| (start, end, text.trim().to_string()))
}

/// Whisper describes non-speech as `[Music]` or `(applause)`; those are not captions.
fn is_sound_annotation(text: &str) -> bool {
    let t = text.trim();
    let wrapped = |open: char, close: char| {
        t.starts_with(open) && t.ends_with(close) && t.matches(open).count() == 1
    };
    !t.chars().any(char::is_alphanumeric) || wrapped('[', ']') || wrapped('(', ')')
}

/// Splits one utterance into subtitle-sized cues, sharing its time by text length.
pub fn split_transcript_cues(
    text: &str,
    start: f64,
    end: f64,
    max_chars: usize,
) -> Vec<SubtitleCue> {
    let max_chars = max_chars.max(8);
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for word in text.split_whitespace() {
        // Languages written without spaces arrive as one long "word".
        let chars: Vec<char> = word.chars().collect();
        for (i, piece) in chars.chunks(max_chars).enumerate() {
            let sep = usize::from(i == 0 && current_len > 0);
            if current_len > 0 && current_len + sep + piece.len() > max_chars {
                chunks.push(std::mem::take(&mut current));
                current_len = 0;
            }
            if i == 0 && current_len > 0 {
                current.push(' ');
                current_len += 1;
            }
            current.extend(piece);
            current_len += piece.len();
        }
    }
    if current_len > 0 {
        chunks.push(current);
    }
    let total: usize = chunks.iter().map(|c| c.chars().count()).sum();
    let mut done = 0usize;
    chunks
        .into_iter()
        .map(|text| {
            let at = |n: usize| start + (end - start) * n as f64 / total as f64;
            let start_secs = at(done);
            done += text.chars().count();
            SubtitleCue {
                start_secs,
                end_secs: at(done),
                text,
            }
        })
        .collect()
}

/// Plain transcript text, optionally with `[mm:ss]` timestamps per cue.
pub fn cues_to_transcript_text(cues: &[SubtitleCue], timestamps: bool) -> String {
    if !timestamps {
        return cues
            .iter()
            .map(|c| c.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
    }
    cues.iter()
        .map(|c| {
            let s = c.start_secs.max(0.0) as u64;
            let stamp = if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            } else {
                format!("{:02}:{:02}", s / 60, s % 60)
            };
            format!("[{stamp}] {}", c.text.trim())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Saves a transcript as `.srt`, `.vtt` or plain `.txt` depending on the extension.
pub fn save_transcript_file(cues: &[SubtitleCue], output: &Path, timestamps: bool) -> Result<()> {
    let ext = output
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "srt" | "vtt" => save_subtitle_file(cues, output).map(|_| ()),
        "txt" => {
            let mut text = cues_to_transcript_text(cues, timestamps);
            text.push('\n');
            std::fs::write(output, text)?;
            Ok(())
        }
        _ => Err(WandelError::UnsupportedFormat(format!(
            "transcript output '.{ext}' (use .srt, .vtt or .txt)"
        ))),
    }
}

fn hide_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

/// Kills the child if transcription returns early (cancel or error).
struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs `cmd`, passing each stderr line to `on_line`, and stops promptly when cancelled.
fn run_streaming(
    mut cmd: Command,
    what: &str,
    cancel: &AtomicBool,
    mut on_line: impl FnMut(&str),
) -> Result<()> {
    hide_window(&mut cmd);
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| WandelError::InvalidSettings(format!("Failed to launch {what}: {e}")))?;
    let mut child = KillOnDrop(child);
    let stderr = child.0.stderr.take().expect("stderr is piped");
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            if tx
                .send(String::from_utf8_lossy(&buf).trim_end().to_string())
                .is_err()
            {
                break;
            }
            buf.clear();
        }
    });
    let mut last_line = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(WandelError::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(line) => {
                on_line(&line);
                if !line.trim().is_empty() {
                    last_line = line;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.0.wait()?;
    if !status.success() {
        return Err(WandelError::InvalidSettings(format!(
            "{what} failed: {}",
            last_line.trim()
        )));
    }
    Ok(())
}

/// Transcribes the speech of any audio or video file offline.
pub fn transcribe_media(
    input: &Path,
    opts: &TranscribeOptions,
    ffmpeg_path: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(TranscribeProgress),
) -> Result<TranscriptResult> {
    if !input.is_file() {
        return Err(WandelError::InvalidSettings(format!(
            "File not found: {}",
            input.display()
        )));
    }
    let language = opts.language.as_deref().unwrap_or("").trim().to_lowercase();
    if !WHISPER_LANGUAGES.iter().any(|(code, _)| *code == language) {
        return Err(WandelError::InvalidSettings(format!(
            "Unsupported transcript language '{language}'"
        )));
    }
    let start = opts.start_secs.max(0.0);
    if opts.end_secs.is_some_and(|end| end <= start) {
        return Err(WandelError::InvalidSettings(
            "Transcript end must be after its start.".into(),
        ));
    }
    let size = resolve_model_size(opts.model_id.as_deref())?;
    let tool = find_sherpa_binary(ASR_TOOL).ok_or_else(|| {
        WandelError::InvalidSettings(
            "Speech runtime is not installed yet. Download a Whisper model first.".into(),
        )
    })?;

    on_progress(TranscribeProgress {
        stage: "preparing".into(),
        percent: 0.0,
        latest_text: None,
    });

    let work = tempfile::tempdir()?;
    let wav: PathBuf = work.path().join("speech.wav");
    let mut decode = Command::new(ffmpeg_path);
    decode.args([
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-ss",
        &format!("{start:.3}"),
    ]);
    if let Some(end) = opts.end_secs {
        decode.args(["-t", &format!("{:.3}", end - start)]);
    }
    decode
        .arg("-i")
        .arg(input)
        .args(["-map", "0:a:0", "-vn", "-af"])
        .arg(format!("apad=pad_dur={TAIL_SILENCE_SECS}"))
        .args(["-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(&wav);
    let mut no_audio = false;
    run_streaming(decode, "Audio decoding", cancel, |line| {
        no_audio |= line.contains("matches no streams");
    })
    .map_err(|e| {
        if no_audio {
            WandelError::InvalidSettings("This file has no audio track to transcribe.".into())
        } else {
            e
        }
    })?;
    // 16-bit mono at 16 kHz is 32000 bytes per second.
    let duration = (std::fs::metadata(&wav)?.len() as f64 / 32_000.0 - TAIL_SILENCE_SECS).max(0.0);

    let models = ai_models_dir(AiModelCategory::Stt).join("whisper");
    let threads = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 6))
        .unwrap_or(2);
    let file_arg = |flag: &str, name: String| {
        let mut arg = std::ffi::OsString::from(format!("--{flag}="));
        arg.push(models.join(name));
        arg
    };
    let mut asr = Command::new(&tool);
    asr.arg(file_arg("silero-vad-model", VAD_FILE.to_string()))
        .arg(file_arg(
            "whisper-encoder",
            format!("{size}-encoder.int8.onnx"),
        ))
        .arg(file_arg(
            "whisper-decoder",
            format!("{size}-decoder.int8.onnx"),
        ))
        .arg(file_arg("tokens", format!("{size}-tokens.txt")))
        .arg(format!("--num-threads={threads}"))
        .arg(format!(
            "--whisper-task={}",
            if opts.translate_to_english {
                "translate"
            } else {
                "transcribe"
            }
        ));
    if !language.is_empty() {
        asr.arg(format!("--whisper-language={language}"));
    }
    asr.arg(&wav);
    if let Some(root) = tool.parent().and_then(Path::parent) {
        let lib = root.join("lib");
        if lib.is_dir() {
            #[cfg(target_os = "macos")]
            asr.env("DYLD_LIBRARY_PATH", &lib);
            #[cfg(target_os = "linux")]
            asr.env("LD_LIBRARY_PATH", &lib);
            #[cfg(target_os = "windows")]
            {
                let mut paths = vec![lib.clone()];
                paths.extend(std::env::split_paths(
                    &std::env::var_os("PATH").unwrap_or_default(),
                ));
                if let Ok(joined) = std::env::join_paths(paths) {
                    asr.env("PATH", joined);
                }
            }
        }
    }

    let mut cues: Vec<SubtitleCue> = Vec::new();
    run_streaming(asr, "Speech recognition", cancel, |line| {
        let Some((seg_start, seg_end, text)) = parse_segment_line(line) else {
            return;
        };
        let seg_end = if duration > 0.0 {
            seg_end.min(duration)
        } else {
            seg_end
        };
        let percent = if duration > 0.0 {
            (seg_end / duration * 100.0).clamp(0.0, 99.0)
        } else {
            0.0
        };
        let speech = !is_sound_annotation(&text) && seg_end > seg_start;
        if speech {
            cues.extend(split_transcript_cues(
                &text,
                start + seg_start,
                start + seg_end,
                opts.max_chars,
            ));
        }
        on_progress(TranscribeProgress {
            stage: "transcribing".into(),
            percent,
            latest_text: speech.then_some(text),
        });
    })?;

    on_progress(TranscribeProgress {
        stage: "complete".into(),
        percent: 100.0,
        latest_text: None,
    });
    Ok(TranscriptResult {
        text: cues_to_transcript_text(&cues, false),
        cues,
        duration_secs: duration,
        model_used: format!("whisper-{size}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_runtime_segment_lines() {
        assert_eq!(
            parse_segment_line("0.102 -- 3.500:  Welcome: to Wandel."),
            Some((0.102, 3.5, "Welcome: to Wandel.".to_string()))
        );
        assert_eq!(parse_segment_line("Elapsed seconds: 5.9 s"), None);
        assert_eq!(parse_segment_line("num threads: 2"), None);
    }

    #[test]
    fn ignores_sound_annotations_only() {
        assert!(is_sound_annotation("[Music]"));
        assert!(is_sound_annotation("(applause)"));
        assert!(is_sound_annotation(" ... "));
        assert!(!is_sound_annotation("(Laughs) That is great (really)"));
        assert!(!is_sound_annotation("Hello."));
    }

    #[test]
    fn splits_long_utterances_without_losing_time_or_words() {
        let text = "one two three four five six seven eight nine ten";
        let cues = split_transcript_cues(text, 2.0, 8.0, 16);
        assert!(cues.len() > 1);
        assert!(cues.iter().all(|c| c.text.chars().count() <= 16));
        assert_eq!(cues_to_transcript_text(&cues, false), text);
        assert!((cues[0].start_secs - 2.0).abs() < 1e-9);
        assert!((cues.last().unwrap().end_secs - 8.0).abs() < 1e-9);
        assert!(cues.windows(2).all(|w| w[0].end_secs == w[1].start_secs));
        assert!(split_transcript_cues("  ", 0.0, 1.0, 16).is_empty());
    }

    #[test]
    fn splits_text_written_without_spaces() {
        let cues = split_transcript_cues(&"字".repeat(50), 0.0, 5.0, 20);
        assert_eq!(cues.len(), 3);
        assert!(cues.iter().all(|c| c.text.chars().count() <= 20));
    }

    #[test]
    fn formats_timestamps() {
        let cue = |s: f64| SubtitleCue {
            start_secs: s,
            end_secs: s + 1.0,
            text: "Hi".into(),
        };
        assert_eq!(
            cues_to_transcript_text(&[cue(65.4), cue(3661.0)], true),
            "[01:05] Hi\n[1:01:01] Hi"
        );
    }

    #[test]
    fn whisper_models_are_checksummed_and_mirrored() {
        for spec in whisper_model_specs("https://m.example") {
            assert_eq!(
                spec.total_size_bytes,
                spec.files.iter().map(|f| f.size_bytes).sum::<u64>()
            );
            for f in &spec.files {
                assert!(f.primary_url.starts_with("https://m.example/stt/"));
                assert!(f.fallback_url.is_some());
                assert_eq!(f.sha256.as_ref().unwrap().len(), 64);
            }
        }
    }
}
