use crate::error::{Result, WandelError};
use crate::image_engine::{format_srt, generate_srt_from_text};
use crate::pdf_engine::extract_pdf_text;
use crate::settings::MediaBrandingSettings;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Default public CDN domain for Wandel on-demand AI models (TTS + LLMs).
pub const WANDEL_MODELS_BASE_URL: &str = "https://wandel.meghrazchi.com";

/// Resolves the active AI model mirror base URL:
/// explicit `override_url` -> `WANDEL_MODELS_BASE_URL` env var -> default `https://wandel.meghrazchi.com`.
pub fn resolve_models_base_url(override_url: Option<&str>) -> String {
    let raw = override_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            std::env::var("WANDEL_MODELS_BASE_URL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| WANDEL_MODELS_BASE_URL.to_string());
    raw.trim_end_matches('/').to_string()
}

fn mirror_label_from_url(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("primary")
        .to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiModelCategory {
    Tts,
    Llm,
    /// Speech-to-text (Whisper) models used by auto transcript.
    Stt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TtsEngineKind {
    #[default]
    Auto,
    System,
    Piper,
    Kokoro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TtsAudioFormat {
    #[default]
    Mp3,
    Wav,
    M4a,
    Flac,
    Ogg,
}

impl TtsAudioFormat {
    pub fn ext(self) -> &'static str {
        match self {
            TtsAudioFormat::Mp3 => "mp3",
            TtsAudioFormat::Wav => "wav",
            TtsAudioFormat::M4a => "m4a",
            TtsAudioFormat::Flac => "flac",
            TtsAudioFormat::Ogg => "ogg",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelFileSpec {
    pub file_name: String,
    pub primary_url: String,
    pub fallback_url: Option<String>,
    pub sha256: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelSpec {
    pub id: String,
    pub name: String,
    pub category: AiModelCategory,
    pub mode: String,
    pub language: String,
    pub quality: String,
    pub description: String,
    pub total_size_bytes: u64,
    pub files: Vec<AiModelFileSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelStatus {
    pub spec: AiModelSpec,
    pub installed: bool,
    pub installed_bytes: u64,
    pub partial_bytes: u64,
    pub local_path: Option<String>,
    pub runtime_installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub model_id: String,
    pub category: AiModelCategory,
    pub file_name: String,
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bytes_per_sec: f64,
    pub eta_secs: Option<f64>,
    pub active_mirror: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsVoiceInfo {
    pub id: String,
    pub name: String,
    pub language: String,
    pub engine: TtsEngineKind,
    pub installed: bool,
    pub quality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsOptions {
    pub text: String,
    #[serde(default)]
    pub engine: TtsEngineKind,
    #[serde(default)]
    pub voice_id: Option<String>,
    #[serde(default = "default_tts_speed")]
    pub speed: f64,
    #[serde(default)]
    pub pitch_semitones: f64,
    #[serde(default)]
    pub format: TtsAudioFormat,
    #[serde(default)]
    pub normalize_lufs: bool,
    #[serde(default)]
    pub generate_srt: bool,
    #[serde(default)]
    pub branding: MediaBrandingSettings,
}

fn default_tts_speed() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsResult {
    pub output_path: String,
    pub srt_path: Option<String>,
    pub duration_secs: f64,
    pub output_bytes: u64,
    pub engine_used: String,
    pub voice_used: String,
}

/// Persistent OS App Data directory for Wandel on-demand AI models (`tts` or `llm`).
pub fn ai_models_dir(category: AiModelCategory) -> PathBuf {
    let base = dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("app.wandel.converter")
        .join("models");
    match category {
        AiModelCategory::Tts => base.join("tts"),
        AiModelCategory::Llm => base.join("llm"),
        AiModelCategory::Stt => base.join("stt"),
    }
}

pub fn piper_runtime_dir() -> PathBuf {
    ai_models_dir(AiModelCategory::Tts).join("runtime")
}

pub fn kokoro_runtime_dir() -> PathBuf {
    ai_models_dir(AiModelCategory::Tts).join("kokoro_runtime")
}

pub fn kokoro_model_dir() -> PathBuf {
    ai_models_dir(AiModelCategory::Tts)
        .join("kokoro")
        .join("kokoro-multi-lang-v1_0")
}

/// All 54 official Kokoro-82M v1.0 studio speakers (`kokoro-multi-lang-v1_0`, speaker IDs 0..53).
const KOKORO_SPEAKERS: &[(&str, &str, &str, u32)] = &[
    ("kokoro:af_alloy", "Alloy (US Female)", "en-US", 0),
    ("kokoro:af_aoede", "Aoede (US Female)", "en-US", 1),
    ("kokoro:af_bella", "Bella (US Female)", "en-US", 2),
    ("kokoro:af_heart", "Heart (US Female)", "en-US", 3),
    ("kokoro:af_jessica", "Jessica (US Female)", "en-US", 4),
    ("kokoro:af_kore", "Kore (US Female)", "en-US", 5),
    ("kokoro:af_nicole", "Nicole (US Female · Soft)", "en-US", 6),
    ("kokoro:af_nova", "Nova (US Female)", "en-US", 7),
    ("kokoro:af_river", "River (US Female)", "en-US", 8),
    ("kokoro:af_sarah", "Sarah (US Female)", "en-US", 9),
    ("kokoro:af_sky", "Sky (US Female)", "en-US", 10),
    ("kokoro:am_adam", "Adam (US Male)", "en-US", 11),
    ("kokoro:am_echo", "Echo (US Male)", "en-US", 12),
    ("kokoro:am_eric", "Eric (US Male)", "en-US", 13),
    ("kokoro:am_fenrir", "Fenrir (US Male)", "en-US", 14),
    ("kokoro:am_liam", "Liam (US Male)", "en-US", 15),
    ("kokoro:am_michael", "Michael (US Male)", "en-US", 16),
    ("kokoro:am_onyx", "Onyx (US Male)", "en-US", 17),
    ("kokoro:am_puck", "Puck (US Male)", "en-US", 18),
    ("kokoro:am_santa", "Santa (US Male)", "en-US", 19),
    ("kokoro:bf_alice", "Alice (UK Female)", "en-GB", 20),
    ("kokoro:bf_emma", "Emma (UK Female)", "en-GB", 21),
    ("kokoro:bf_isabella", "Isabella (UK Female)", "en-GB", 22),
    ("kokoro:bf_lily", "Lily (UK Female)", "en-GB", 23),
    ("kokoro:bm_daniel", "Daniel (UK Male)", "en-GB", 24),
    ("kokoro:bm_fable", "Fable (UK Male)", "en-GB", 25),
    ("kokoro:bm_george", "George (UK Male)", "en-GB", 26),
    ("kokoro:bm_lewis", "Lewis (UK Male)", "en-GB", 27),
    ("kokoro:ef_dora", "Dora (Spanish Female)", "es-ES", 28),
    ("kokoro:em_alex", "Alex (Spanish Male)", "es-ES", 29),
    ("kokoro:ff_siwis", "Siwis (French Female)", "fr-FR", 30),
    ("kokoro:hf_alpha", "Alpha (Hindi Female)", "hi-IN", 31),
    ("kokoro:hf_beta", "Beta (Hindi Female)", "hi-IN", 32),
    ("kokoro:hm_omega", "Omega (Hindi Male)", "hi-IN", 33),
    ("kokoro:hm_psi", "Psi (Hindi Male)", "hi-IN", 34),
    ("kokoro:if_sara", "Sara (Italian Female)", "it-IT", 35),
    ("kokoro:im_nicola", "Nicola (Italian Male)", "it-IT", 36),
    ("kokoro:jf_alpha", "Alpha (Japanese Female)", "ja-JP", 37),
    (
        "kokoro:jf_gongitsune",
        "Gongitsune (Japanese Female)",
        "ja-JP",
        38,
    ),
    ("kokoro:jf_nezumi", "Nezumi (Japanese Female)", "ja-JP", 39),
    (
        "kokoro:jf_tebukuro",
        "Tebukuro (Japanese Female)",
        "ja-JP",
        40,
    ),
    ("kokoro:jm_kumo", "Kumo (Japanese Male)", "ja-JP", 41),
    ("kokoro:pf_dora", "Dora (Portuguese Female)", "pt-BR", 42),
    ("kokoro:pm_alex", "Alex (Portuguese Male)", "pt-BR", 43),
    ("kokoro:pm_santa", "Santa (Portuguese Male)", "pt-BR", 44),
    ("kokoro:zf_xiaobei", "Xiaobei (Chinese Female)", "zh-CN", 45),
    ("kokoro:zf_xiaoni", "Xiaoni (Chinese Female)", "zh-CN", 46),
    (
        "kokoro:zf_xiaoxiao",
        "Xiaoxiao (Chinese Female)",
        "zh-CN",
        47,
    ),
    ("kokoro:zf_xiaoyi", "Xiaoyi (Chinese Female)", "zh-CN", 48),
    ("kokoro:zm_yunjian", "Yunjian (Chinese Male)", "zh-CN", 49),
    ("kokoro:zm_yunxi", "Yunxi (Chinese Male)", "zh-CN", 50),
    ("kokoro:zm_yunxia", "Yunxia (Chinese Male)", "zh-CN", 51),
    ("kokoro:zm_yunyang", "Yunyang (Chinese Male)", "zh-CN", 52),
    ("kokoro:em_santa", "Santa (Spanish Male)", "es-ES", 53),
];

/// Locates the `sherpa-onnx-offline-tts` runtime binary for Kokoro-82M.
pub fn find_kokoro_binary() -> Option<PathBuf> {
    find_sherpa_binary("sherpa-onnx-offline-tts")
}

/// Locates a tool of the shared `sherpa-onnx` runtime (downloaded runtime first, then PATH).
pub(crate) fn find_sherpa_binary(tool: &str) -> Option<PathBuf> {
    let bin_name = if cfg!(target_os = "windows") {
        format!("{tool}.exe")
    } else {
        tool.to_string()
    };
    let rt_dir = kokoro_runtime_dir();
    if rt_dir.is_dir() {
        for entry in walkdir::WalkDir::new(&rt_dir)
            .max_depth(4)
            .into_iter()
            .flatten()
        {
            if entry.file_type().is_file() && entry.file_name() == bin_name.as_str() {
                return Some(entry.into_path());
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(&bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn kokoro_model_files_ready() -> bool {
    let dir = kokoro_model_dir();
    dir.join("model.onnx").is_file()
        && dir.join("voices.bin").is_file()
        && dir.join("tokens.txt").is_file()
}

/// Locates the Piper CLI binary (either downloaded in Wandel's runtime dir or installed on PATH).
pub fn find_piper_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(target_os = "windows") {
        "piper.exe"
    } else {
        "piper"
    };
    let rt_dir = piper_runtime_dir();
    let direct = rt_dir.join(bin_name);
    if direct.is_file() {
        return Some(direct);
    }
    let nested = rt_dir.join("piper").join(bin_name);
    if nested.is_file() {
        return Some(nested);
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn piper_voice_spec(
    base_url: &str,
    id: &str,
    name: &str,
    language: &str,
    quality: &str,
    description: &str,
    hf_rel_path: &str,
    onnx_size: u64,
) -> AiModelSpec {
    let onnx_file = format!("{}.onnx", id);
    let json_file = format!("{}.onnx.json", id);
    let hf_base = "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0";
    AiModelSpec {
        id: id.to_string(),
        name: name.to_string(),
        category: AiModelCategory::Tts,
        mode: "piper".to_string(),
        language: language.to_string(),
        quality: quality.to_string(),
        description: description.to_string(),
        total_size_bytes: onnx_size + 8_192,
        files: vec![
            AiModelFileSpec {
                file_name: onnx_file.clone(),
                primary_url: format!("{}/tts/piper/{}", base_url, onnx_file),
                fallback_url: Some(format!("{}/{}.onnx", hf_base, hf_rel_path)),
                sha256: None,
                size_bytes: onnx_size,
            },
            AiModelFileSpec {
                file_name: json_file.clone(),
                primary_url: format!("{}/tts/piper/{}", base_url, json_file),
                fallback_url: Some(format!("{}/{}.onnx.json", hf_base, hf_rel_path)),
                sha256: None,
                size_bytes: 8_192,
            },
        ],
    }
}

/// Built-in curated catalog of TTS neural voices and Local GGUF LLMs using default or env base URL.
pub fn builtin_ai_model_catalog() -> Vec<AiModelSpec> {
    builtin_ai_model_catalog_with_base(None)
}

/// Built-in curated catalog of TTS neural voices and Local GGUF LLMs using a custom base URL.
pub fn builtin_ai_model_catalog_with_base(base_url: Option<&str>) -> Vec<AiModelSpec> {
    let base = resolve_models_base_url(base_url);
    let mut specs = vec![
        // --- Kokoro-82M Studio Neural TTS (53 Voices, Multi-Language) ---
        AiModelSpec {
            id: "kokoro-multi-lang-v1_0".to_string(),
            name: "Kokoro-82M Studio (53 Voices, Multi-Lang)".to_string(),
            category: AiModelCategory::Tts,
            mode: "kokoro".to_string(),
            language: "EN / ES / FR / JA / ZH / HI".to_string(),
            quality: "Studio HD (Kokoro-82M)".to_string(),
            description: "Broadcast-grade 82M-param neural TTS unlocking 53 natural speakers (Heart, Bella, Adam, Emma, George, and more) in one pack.".to_string(),
            total_size_bytes: 348_000_000,
            files: vec![AiModelFileSpec {
                file_name: "kokoro-multi-lang-v1_0.tar.bz2".to_string(),
                primary_url: format!(
                    "{}/tts/kokoro/kokoro-multi-lang-v1_0.tar.bz2",
                    base
                ),
                fallback_url: Some(
                    "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2"
                        .to_string(),
                ),
                sha256: None,
                size_bytes: 348_000_000,
            }],
        },
        // --- TTS Neural Voices (Piper ONNX) ---
        piper_voice_spec(
            &base,
            "en_US-amy-medium",
            "Amy (US English)",
            "en-US",
            "Medium (Studio)",
            "Clear, natural female US English narration voice.",
            "en/en_US/amy/medium/en_US-amy-medium",
            63_200_000,
        ),
        piper_voice_spec(
            &base,
            "en_US-lessac-high",
            "Lessac (US English HD)",
            "en-US",
            "High (HD)",
            "Broadcast-quality US English voice ideal for YouTube & courses.",
            "en/en_US/lessac/high/en_US-lessac-high",
            114_000_000,
        ),
        piper_voice_spec(
            &base,
            "en_US-ryan-high",
            "Ryan (US English Male HD)",
            "en-US",
            "High (HD)",
            "Warm, expressive male US English voiceover.",
            "en/en_US/ryan/high/en_US-ryan-high",
            114_000_000,
        ),
        piper_voice_spec(
            &base,
            "en_GB-alba-medium",
            "Alba (UK English)",
            "en-GB",
            "Medium (Studio)",
            "Natural British/Scottish English narration voice.",
            "en/en_GB/alba/medium/en_GB-alba-medium",
            63_200_000,
        ),
        piper_voice_spec(
            &base,
            "de_DE-thorsten-medium",
            "Thorsten (German)",
            "de-DE",
            "Medium (Studio)",
            "Crisp German male narration voice.",
            "de/de_DE/thorsten/medium/de_DE-thorsten-medium",
            63_200_000,
        ),
        piper_voice_spec(
            &base,
            "fa_IR-amir-medium",
            "Amir (Persian / Farsi)",
            "fa-IR",
            "Medium (Studio)",
            "Natural Persian/Farsi voice for narration and audiobooks.",
            "fa/fa_IR/amir/medium/fa_IR-amir-medium",
            63_200_000,
        ),
        piper_voice_spec(
            &base,
            "fr_FR-siwis-medium",
            "Siwis (French)",
            "fr-FR",
            "Medium (Studio)",
            "Clean French female voiceover.",
            "fr/fr_FR/siwis/medium/fr_FR-siwis-medium",
            63_200_000,
        ),
        piper_voice_spec(
            &base,
            "es_ES-davefx-medium",
            "DaveFX (Spanish)",
            "es-ES",
            "Medium (Studio)",
            "Clear Spanish male narration voice.",
            "es/es_ES/davefx/medium/es_ES-davefx-medium",
            63_200_000,
        ),
        // --- Local Offline LLMs (Quantized GGUF) ---
        AiModelSpec {
            id: "qwen2.5-3b-instruct-q4_k_m".to_string(),
            name: "Qwen 2.5 3B Instruct (Q4_K_M)".to_string(),
            category: AiModelCategory::Llm,
            mode: "gguf".to_string(),
            language: "Multilingual".to_string(),
            quality: "4-bit Quantized".to_string(),
            description: "Fast multilingual LLM for script writing, PDF summaries, and subtitle translation.".to_string(),
            total_size_bytes: 2_050_000_000,
            files: vec![AiModelFileSpec {
                file_name: "qwen2.5-3b-instruct-q4_k_m.gguf".to_string(),
                primary_url: format!(
                    "{}/llm/gguf/qwen2.5-3b-instruct-q4_k_m.gguf",
                    base
                ),
                fallback_url: Some(
                    "https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF/resolve/main/qwen2.5-3b-instruct-q4_k_m.gguf"
                        .to_string(),
                ),
                sha256: None,
                size_bytes: 2_050_000_000,
            }],
        },
        AiModelSpec {
            id: "gemma-3-4b-it-q4_k_m".to_string(),
            name: "Gemma 3 4B Instruct (Q4_K_M)".to_string(),
            category: AiModelCategory::Llm,
            mode: "gguf".to_string(),
            language: "Multilingual".to_string(),
            quality: "4-bit Quantized".to_string(),
            description: "High-quality writing, summarization, and caption generation model.".to_string(),
            total_size_bytes: 2_550_000_000,
            files: vec![AiModelFileSpec {
                file_name: "gemma-3-4b-it-q4_k_m.gguf".to_string(),
                primary_url: format!(
                    "{}/llm/gguf/gemma-3-4b-it-q4_k_m.gguf",
                    base
                ),
                fallback_url: Some(
                    "https://huggingface.co/bartowski/google_gemma-3-4b-it-GGUF/resolve/main/google_gemma-3-4b-it-Q4_K_M.gguf"
                        .to_string(),
                ),
                sha256: None,
                size_bytes: 2_550_000_000,
            }],
        },
        AiModelSpec {
            id: "phi-4-mini-instruct-q4_k_m".to_string(),
            name: "Phi-4 Mini 3.8B Instruct (Q4_K_M)".to_string(),
            category: AiModelCategory::Llm,
            mode: "gguf".to_string(),
            language: "English / Multi".to_string(),
            quality: "4-bit Quantized".to_string(),
            description: "Compact MIT-licensed reasoning and document summarization model.".to_string(),
            total_size_bytes: 2_490_000_000,
            files: vec![AiModelFileSpec {
                file_name: "phi-4-mini-instruct-q4_k_m.gguf".to_string(),
                primary_url: format!(
                    "{}/llm/gguf/phi-4-mini-instruct-q4_k_m.gguf",
                    base
                ),
                fallback_url: Some(
                    "https://huggingface.co/bartowski/microsoft_Phi-4-mini-instruct-GGUF/resolve/main/microsoft_Phi-4-mini-instruct-Q4_K_M.gguf"
                        .to_string(),
                ),
                sha256: None,
                size_bytes: 2_490_000_000,
            }],
        },
    ];
    specs.extend(crate::transcribe_engine::whisper_model_specs(&base));
    specs
}

/// Fetches optional remote `manifest.json` from `<base_url>/{tts,llm}/manifest.json`
/// and merges any new entries into the built-in catalog. Gracefully returns built-in catalog offline.
pub fn fetch_ai_model_catalog(
    category: Option<AiModelCategory>,
    refresh_remote: bool,
) -> Vec<AiModelSpec> {
    fetch_ai_model_catalog_with_base(category, refresh_remote, None)
}

pub fn fetch_ai_model_catalog_with_base(
    category: Option<AiModelCategory>,
    refresh_remote: bool,
    base_url: Option<&str>,
) -> Vec<AiModelSpec> {
    let base = resolve_models_base_url(base_url);
    let mut specs = builtin_ai_model_catalog_with_base(Some(&base));
    if refresh_remote {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(4))
            .timeout_read(Duration::from_secs(6))
            .build();
        let categories = match category {
            Some(c) => vec![c],
            None => vec![
                AiModelCategory::Tts,
                AiModelCategory::Llm,
                AiModelCategory::Stt,
            ],
        };
        for cat in categories {
            let sub = match cat {
                AiModelCategory::Tts => "tts",
                AiModelCategory::Llm => "llm",
                AiModelCategory::Stt => "stt",
            };
            let url = format!("{}/{}/manifest.json", base, sub);
            if let Ok(resp) = agent.get(&url).call() {
                if let Ok(remote_specs) = resp.into_json::<Vec<AiModelSpec>>() {
                    for r in remote_specs {
                        if let Some(pos) = specs.iter().position(|s| s.id == r.id) {
                            specs[pos] = r;
                        } else {
                            specs.push(r);
                        }
                    }
                }
            }
        }
    }
    if let Some(cat) = category {
        specs.retain(|s| s.category == cat);
    }
    specs
}

fn model_file_dest(spec: &AiModelSpec, file: &AiModelFileSpec) -> PathBuf {
    ai_models_dir(spec.category)
        .join(&spec.mode)
        .join(&file.file_name)
}

/// Lists all AI models (TTS voices and/or LLMs) along with local installation & partial-resume status.
pub fn list_ai_models(
    category: Option<AiModelCategory>,
    refresh_remote: bool,
) -> Vec<AiModelStatus> {
    list_ai_models_with_base(category, refresh_remote, None)
}

/// Lists all AI models using an optional custom mirror base URL.
pub fn list_ai_models_with_base(
    category: Option<AiModelCategory>,
    refresh_remote: bool,
    base_url: Option<&str>,
) -> Vec<AiModelStatus> {
    let specs = fetch_ai_model_catalog_with_base(category, refresh_remote, base_url);
    let piper_rt = find_piper_binary().is_some();
    let kokoro_rt = find_kokoro_binary().is_some();
    let asr_rt = find_sherpa_binary(crate::transcribe_engine::ASR_TOOL).is_some();
    specs
        .into_iter()
        .map(|spec| {
            if spec.category == AiModelCategory::Tts && spec.mode == "kokoro" {
                let installed = kokoro_model_files_ready();
                let mut installed_bytes = 0u64;
                if installed {
                    for e in walkdir::WalkDir::new(kokoro_model_dir())
                        .into_iter()
                        .flatten()
                    {
                        if let Ok(m) = e.metadata() {
                            if m.is_file() {
                                installed_bytes += m.len();
                            }
                        }
                    }
                }
                let mut partial_bytes = 0u64;
                for f in &spec.files {
                    let dest = model_file_dest(&spec, f);
                    let part = PathBuf::from(format!("{}.part", dest.display()));
                    if let Ok(pmeta) = fs::metadata(&part) {
                        partial_bytes += pmeta.len();
                    }
                }
                return AiModelStatus {
                    installed,
                    installed_bytes,
                    partial_bytes,
                    local_path: if installed {
                        Some(kokoro_model_dir().to_string_lossy().into_owned())
                    } else {
                        None
                    },
                    runtime_installed: kokoro_rt,
                    spec,
                };
            }
            let mut all_present = !spec.files.is_empty();
            let mut installed_bytes = 0u64;
            let mut partial_bytes = 0u64;
            let mut primary_path: Option<String> = None;
            for (idx, f) in spec.files.iter().enumerate() {
                let dest = model_file_dest(&spec, f);
                if idx == 0 {
                    primary_path = Some(dest.to_string_lossy().into_owned());
                }
                if let Ok(meta) = fs::metadata(&dest) {
                    installed_bytes += meta.len();
                } else {
                    all_present = false;
                    let part = PathBuf::from(format!("{}.part", dest.display()));
                    if let Ok(pmeta) = fs::metadata(&part) {
                        partial_bytes += pmeta.len();
                    }
                }
            }
            AiModelStatus {
                runtime_installed: match spec.category {
                    AiModelCategory::Tts => piper_rt,
                    AiModelCategory::Stt => asr_rt,
                    AiModelCategory::Llm => true,
                },
                installed: all_present,
                installed_bytes,
                partial_bytes,
                local_path: if all_present { primary_path } else { None },
                spec,
            }
        })
        .collect()
}

/// Computes the lowercase hex SHA-256 digest of a file.
pub fn compute_file_sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    Ok(hex)
}

/// Verifies a file's SHA-256 checksum against an expected hex string (case-insensitive).
pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool> {
    let actual = compute_file_sha256(path)?;
    Ok(actual.eq_ignore_ascii_case(expected_hex.trim()))
}

#[allow(clippy::too_many_arguments)]
fn download_file_with_resume<F>(
    model_id: &str,
    category: AiModelCategory,
    file_name: &str,
    primary_url: &str,
    fallback_url: Option<&str>,
    dest: &Path,
    expected_size: u64,
    expected_sha256: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<()>
where
    F: FnMut(ModelDownloadProgress),
{
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let part_path = PathBuf::from(format!("{}.part", dest.display()));
    let primary_label = mirror_label_from_url(primary_url);
    let mut candidates: Vec<(&str, String)> = vec![(primary_url, primary_label)];
    if let Some(fb) = fallback_url {
        candidates.push((fb, mirror_label_from_url(fb)));
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(45))
        .build();

    let mut last_err: Option<String> = None;

    for (url, mirror_label) in candidates {
        if cancel.load(Ordering::Relaxed) {
            on_progress(ModelDownloadProgress {
                model_id: model_id.to_string(),
                category,
                file_name: file_name.to_string(),
                stage: "cancelled".to_string(),
                downloaded_bytes: 0,
                total_bytes: expected_size,
                percent: 0.0,
                speed_bytes_per_sec: 0.0,
                eta_secs: None,
                active_mirror: mirror_label.to_string(),
                message: Some("Download cancelled".to_string()),
            });
            return Err(WandelError::Cancelled);
        }

        let existing_len = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        on_progress(ModelDownloadProgress {
            model_id: model_id.to_string(),
            category,
            file_name: file_name.to_string(),
            stage: "connecting".to_string(),
            downloaded_bytes: existing_len,
            total_bytes: expected_size,
            percent: if expected_size > 0 {
                (existing_len as f64 / expected_size as f64 * 100.0).min(99.9)
            } else {
                0.0
            },
            speed_bytes_per_sec: 0.0,
            eta_secs: None,
            active_mirror: mirror_label.to_string(),
            message: Some(format!("Connecting to {}...", mirror_label)),
        });

        let mut req = agent.get(url);
        if existing_len > 0 {
            req = req.set("Range", &format!("bytes={}-", existing_len));
        }

        let resp = match req.call() {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(format!("{} failed: {}", mirror_label, e));
                continue;
            }
        };

        let status = resp.status();
        let resumed = status == 206 && existing_len > 0;
        let content_len = resp
            .header("Content-Length")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let total_bytes = if resumed {
            existing_len + content_len
        } else if content_len > 0 {
            content_len
        } else {
            expected_size
        };

        let mut out_file = if resumed {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)?
        } else {
            File::create(&part_path)?
        };
        let mut downloaded = if resumed { existing_len } else { 0 };
        let session_start_bytes = downloaded;
        let start_time = Instant::now();
        let mut last_emit = Instant::now();

        let mut reader = resp.into_reader();
        let mut buf = [0u8; 65536];
        let mut stream_err: Option<String> = None;

        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = out_file.flush();
                on_progress(ModelDownloadProgress {
                    model_id: model_id.to_string(),
                    category,
                    file_name: file_name.to_string(),
                    stage: "cancelled".to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes,
                    percent: if total_bytes > 0 {
                        (downloaded as f64 / total_bytes as f64 * 100.0).min(100.0)
                    } else {
                        0.0
                    },
                    speed_bytes_per_sec: 0.0,
                    eta_secs: None,
                    active_mirror: mirror_label.to_string(),
                    message: Some("Download paused (progress saved for resume)".to_string()),
                });
                return Err(WandelError::Cancelled);
            }

            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    out_file.write_all(&buf[..n])?;
                    downloaded += n as u64;
                    if last_emit.elapsed() >= Duration::from_millis(100) {
                        let elapsed = start_time.elapsed().as_secs_f64().max(0.05);
                        let speed =
                            (downloaded.saturating_sub(session_start_bytes)) as f64 / elapsed;
                        let remaining = total_bytes.saturating_sub(downloaded);
                        let eta = if speed > 1024.0 && total_bytes > downloaded {
                            Some(remaining as f64 / speed)
                        } else {
                            None
                        };
                        let pct = if total_bytes > 0 {
                            (downloaded as f64 / total_bytes as f64 * 100.0).min(99.9)
                        } else {
                            0.0
                        };
                        on_progress(ModelDownloadProgress {
                            model_id: model_id.to_string(),
                            category,
                            file_name: file_name.to_string(),
                            stage: "downloading".to_string(),
                            downloaded_bytes: downloaded,
                            total_bytes,
                            percent: pct,
                            speed_bytes_per_sec: speed,
                            eta_secs: eta,
                            active_mirror: mirror_label.to_string(),
                            message: None,
                        });
                        last_emit = Instant::now();
                    }
                }
                Err(e) => {
                    stream_err = Some(format!("Stream read error from {}: {}", mirror_label, e));
                    break;
                }
            }
        }
        out_file.flush()?;
        drop(out_file);

        if let Some(err_msg) = stream_err {
            last_err = Some(err_msg);
            continue;
        }

        if let Some(sha) = expected_sha256 {
            on_progress(ModelDownloadProgress {
                model_id: model_id.to_string(),
                category,
                file_name: file_name.to_string(),
                stage: "verifying_sha256".to_string(),
                downloaded_bytes: downloaded,
                total_bytes: total_bytes.max(downloaded),
                percent: 99.5,
                speed_bytes_per_sec: 0.0,
                eta_secs: None,
                active_mirror: mirror_label.to_string(),
                message: Some("Verifying SHA-256 checksum...".to_string()),
            });
            if !verify_file_sha256(&part_path, sha)? {
                let _ = fs::remove_file(&part_path);
                last_err = Some(format!(
                    "SHA-256 checksum mismatch for {} from {}",
                    file_name, mirror_label
                ));
                continue;
            }
        }

        fs::rename(&part_path, dest)?;
        return Ok(());
    }

    Err(WandelError::InvalidSettings(last_err.unwrap_or_else(
        || format!("Failed to download {}", file_name),
    )))
}

fn piper_runtime_archive_urls(base_url: &str) -> Option<(&'static str, String, String)> {
    let gh = "https://github.com/rhasspy/piper/releases/download/2023.11.14-2";
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some((
            "piper-macos-arm64.tar.gz",
            format!("{}/tts/runtime/piper-macos-arm64.tar.gz", base_url),
            format!("{}/piper_macos_aarch64.tar.gz", gh),
        ))
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some((
            "piper-macos-x64.tar.gz",
            format!("{}/tts/runtime/piper-macos-x64.tar.gz", base_url),
            format!("{}/piper_macos_x64.tar.gz", gh),
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some((
            "piper-linux-x64.tar.gz",
            format!("{}/tts/runtime/piper-linux-x64.tar.gz", base_url),
            format!("{}/piper_linux_x86_64.tar.gz", gh),
        ))
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some((
            "piper-windows-x64.zip",
            format!("{}/tts/runtime/piper-windows-x64.zip", base_url),
            format!("{}/piper_windows_amd64.zip", gh),
        ))
    } else {
        None
    }
}

/// Downloads and extracts the platform Piper neural TTS runtime on demand if not already installed.
pub fn ensure_piper_runtime<F>(
    model_id: &str,
    base_url: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<PathBuf>
where
    F: FnMut(ModelDownloadProgress),
{
    if let Some(bin) = find_piper_binary() {
        return Ok(bin);
    }
    let base = resolve_models_base_url(base_url);
    let (archive_name, primary, fallback) = piper_runtime_archive_urls(&base).ok_or_else(|| {
        WandelError::InvalidSettings(
            "No prebuilt Piper runtime available for this OS/architecture.".into(),
        )
    })?;
    let rt_dir = piper_runtime_dir();
    fs::create_dir_all(&rt_dir)?;
    let archive_path = rt_dir.join(archive_name);

    download_file_with_resume(
        model_id,
        AiModelCategory::Tts,
        archive_name,
        &primary,
        Some(&fallback),
        &archive_path,
        24_000_000,
        None,
        cancel,
        on_progress,
    )?;

    on_progress(ModelDownloadProgress {
        model_id: model_id.to_string(),
        category: AiModelCategory::Tts,
        file_name: archive_name.to_string(),
        stage: "extracting".to_string(),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 99.0,
        speed_bytes_per_sec: 0.0,
        eta_secs: None,
        active_mirror: "local".to_string(),
        message: Some("Extracting neural TTS runtime...".to_string()),
    });

    if archive_name.ends_with(".zip") {
        let f = File::open(&archive_path)?;
        let mut zip = zip::ZipArchive::new(f).map_err(|e| {
            WandelError::InvalidSettings(format!("Failed to open runtime zip: {}", e))
        })?;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| WandelError::InvalidSettings(format!("Zip read error: {}", e)))?;
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out_path = rt_dir.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out)?;
            }
        }
    } else {
        let f = File::open(&archive_path)?;
        let gz = flate2::read::GzDecoder::new(f);
        let mut archive = tar::Archive::new(gz);
        archive.unpack(&rt_dir)?;
    }
    let _ = fs::remove_file(&archive_path);

    let bin = find_piper_binary().ok_or_else(|| {
        WandelError::InvalidSettings(
            "Piper binary not found after extracting runtime archive.".into(),
        )
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&bin) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&bin, perms);
        }
    }

    Ok(bin)
}

fn extract_archive_to_dir(archive_path: &Path, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    let name = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    if name.ends_with(".zip") {
        let f = File::open(archive_path)?;
        let mut zip = zip::ZipArchive::new(f)
            .map_err(|e| WandelError::InvalidSettings(format!("Failed to open zip: {}", e)))?;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| WandelError::InvalidSettings(format!("Zip read error: {}", e)))?;
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out_path = out_dir.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out)?;
            }
        }
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let f = File::open(archive_path)?;
        let gz = flate2::read::GzDecoder::new(f);
        let mut archive = tar::Archive::new(gz);
        archive.unpack(out_dir)?;
    } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") {
        let status = Command::new("tar")
            .arg("-xjf")
            .arg(archive_path)
            .arg("-C")
            .arg(out_dir)
            .status()
            .map_err(|e| WandelError::InvalidSettings(format!("Failed to run tar -xjf: {}", e)))?;
        if !status.success() {
            return Err(WandelError::InvalidSettings(format!(
                "Failed to extract archive {}",
                name
            )));
        }
    } else {
        return Err(WandelError::InvalidSettings(format!(
            "Unsupported archive format: {}",
            name
        )));
    }
    Ok(())
}

fn kokoro_runtime_archive_urls(base_url: &str) -> Option<(&'static str, String, String)> {
    let gh = "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.11.4";
    if cfg!(target_os = "macos") {
        Some((
            "sherpa-onnx-macos-universal.tar.bz2",
            format!(
                "{}/tts/runtime/sherpa-onnx-macos-universal.tar.bz2",
                base_url
            ),
            format!("{}/sherpa-onnx-v1.11.4-osx-universal2-shared.tar.bz2", gh),
        ))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some((
            "sherpa-onnx-linux-x64.tar.bz2",
            format!("{}/tts/runtime/sherpa-onnx-linux-x64.tar.bz2", base_url),
            format!("{}/sherpa-onnx-v1.11.4-linux-x64-shared.tar.bz2", gh),
        ))
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some((
            "sherpa-onnx-windows-x64.tar.bz2",
            format!("{}/tts/runtime/sherpa-onnx-windows-x64.tar.bz2", base_url),
            format!("{}/sherpa-onnx-v1.11.4-win-x64-shared.tar.bz2", gh),
        ))
    } else {
        None
    }
}

/// Downloads and extracts the `sherpa-onnx` offline TTS runtime on demand for Kokoro-82M.
pub fn ensure_kokoro_runtime<F>(
    model_id: &str,
    base_url: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<PathBuf>
where
    F: FnMut(ModelDownloadProgress),
{
    ensure_sherpa_runtime(
        "sherpa-onnx-offline-tts",
        AiModelCategory::Tts,
        model_id,
        base_url,
        cancel,
        on_progress,
    )
}

/// Makes sure `tool` from the shared `sherpa-onnx` runtime is available, downloading the runtime if needed.
pub(crate) fn ensure_sherpa_runtime<F>(
    tool: &str,
    category: AiModelCategory,
    model_id: &str,
    base_url: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<PathBuf>
where
    F: FnMut(ModelDownloadProgress),
{
    if let Some(bin) = find_sherpa_binary(tool) {
        return Ok(bin);
    }
    let base = resolve_models_base_url(base_url);
    let (archive_name, primary, fallback) =
        kokoro_runtime_archive_urls(&base).ok_or_else(|| {
            WandelError::InvalidSettings(
                "No prebuilt speech (sherpa-onnx) runtime available for this OS/architecture."
                    .into(),
            )
        })?;
    let rt_dir = kokoro_runtime_dir();
    fs::create_dir_all(&rt_dir)?;
    let archive_path = rt_dir.join(archive_name);

    download_file_with_resume(
        model_id,
        category,
        archive_name,
        &primary,
        Some(&fallback),
        &archive_path,
        28_000_000,
        None,
        cancel,
        on_progress,
    )?;

    on_progress(ModelDownloadProgress {
        model_id: model_id.to_string(),
        category,
        file_name: archive_name.to_string(),
        stage: "extracting".to_string(),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 99.0,
        speed_bytes_per_sec: 0.0,
        eta_secs: None,
        active_mirror: "local".to_string(),
        message: Some("Extracting speech runtime...".to_string()),
    });

    extract_archive_to_dir(&archive_path, &rt_dir)?;
    let _ = fs::remove_file(&archive_path);

    let bin = find_sherpa_binary(tool).ok_or_else(|| {
        WandelError::InvalidSettings(format!(
            "{tool} binary not found after extracting runtime archive."
        ))
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&bin) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&bin, perms);
        }
    }
    Ok(bin)
}

/// Downloads an AI model (TTS neural voice or Local GGUF LLM) on demand with live progress & resume.
pub fn download_ai_model<F>(
    model_id: &str,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<AiModelStatus>
where
    F: FnMut(ModelDownloadProgress),
{
    download_ai_model_with_base(model_id, None, cancel, on_progress)
}

/// Downloads an AI model using an optional custom mirror base URL.
pub fn download_ai_model_with_base<F>(
    model_id: &str,
    base_url: Option<&str>,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<AiModelStatus>
where
    F: FnMut(ModelDownloadProgress),
{
    let base = resolve_models_base_url(base_url);
    let specs = fetch_ai_model_catalog_with_base(None, false, Some(&base));
    let spec = specs
        .into_iter()
        .find(|s| s.id == model_id)
        .ok_or_else(|| {
            WandelError::InvalidSettings(format!("Unknown AI model id: {}", model_id))
        })?;

    if spec.category == AiModelCategory::Tts && spec.mode == "piper" {
        ensure_piper_runtime(&spec.id, Some(&base), cancel, &mut on_progress)?;
    } else if spec.category == AiModelCategory::Tts && spec.mode == "kokoro" {
        ensure_kokoro_runtime(&spec.id, Some(&base), cancel, &mut on_progress)?;
    } else if spec.category == AiModelCategory::Stt {
        ensure_sherpa_runtime(
            crate::transcribe_engine::ASR_TOOL,
            AiModelCategory::Stt,
            &spec.id,
            Some(&base),
            cancel,
            &mut on_progress,
        )?;
    }

    for f in &spec.files {
        let dest = model_file_dest(&spec, f);
        let already_extracted_kokoro = spec.category == AiModelCategory::Tts
            && spec.mode == "kokoro"
            && kokoro_model_files_ready();
        if dest.is_file() || already_extracted_kokoro {
            continue;
        }
        download_file_with_resume(
            &spec.id,
            spec.category,
            &f.file_name,
            &f.primary_url,
            f.fallback_url.as_deref(),
            &dest,
            f.size_bytes,
            f.sha256.as_deref(),
            cancel,
            &mut on_progress,
        )?;
        if spec.category == AiModelCategory::Tts && spec.mode == "kokoro" {
            on_progress(ModelDownloadProgress {
                model_id: spec.id.clone(),
                category: spec.category,
                file_name: f.file_name.clone(),
                stage: "extracting".to_string(),
                downloaded_bytes: f.size_bytes,
                total_bytes: f.size_bytes,
                percent: 99.2,
                speed_bytes_per_sec: 0.0,
                eta_secs: None,
                active_mirror: "local".to_string(),
                message: Some("Extracting Kokoro-82M 53-voice model pack...".to_string()),
            });
            let extract_root = ai_models_dir(AiModelCategory::Tts).join("kokoro");
            extract_archive_to_dir(&dest, &extract_root)?;
            let _ = fs::remove_file(&dest);
        }
    }

    on_progress(ModelDownloadProgress {
        model_id: spec.id.clone(),
        category: spec.category,
        file_name: spec
            .files
            .first()
            .map(|f| f.file_name.clone())
            .unwrap_or_default(),
        stage: "complete".to_string(),
        downloaded_bytes: spec.total_size_bytes,
        total_bytes: spec.total_size_bytes,
        percent: 100.0,
        speed_bytes_per_sec: 0.0,
        eta_secs: Some(0.0),
        active_mirror: "local".to_string(),
        message: Some(format!("{} is ready offline.", spec.name)),
    });

    list_ai_models(Some(spec.category), false)
        .into_iter()
        .find(|m| m.spec.id == model_id)
        .ok_or_else(|| {
            WandelError::InvalidSettings("Model status unavailable after download.".into())
        })
}

/// Deletes an installed AI model (and any partial `.part` files) to reclaim disk space.
pub fn delete_ai_model(model_id: &str) -> Result<u64> {
    let specs = fetch_ai_model_catalog(None, false);
    // Whisper models share the voice-activity file; keep it while another one is installed.
    let keep_shared_vad = list_ai_models(Some(AiModelCategory::Stt), false)
        .iter()
        .any(|m| m.installed && m.spec.id != model_id);
    let spec = specs
        .into_iter()
        .find(|s| s.id == model_id)
        .ok_or_else(|| {
            WandelError::InvalidSettings(format!("Unknown AI model id: {}", model_id))
        })?;

    let mut freed = 0u64;
    if spec.category == AiModelCategory::Tts && spec.mode == "kokoro" {
        let kdir = kokoro_model_dir();
        if kdir.is_dir() {
            for e in walkdir::WalkDir::new(&kdir).into_iter().flatten() {
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        freed += m.len();
                    }
                }
            }
            let _ = fs::remove_dir_all(&kdir);
        }
    }
    for f in &spec.files {
        if keep_shared_vad && f.file_name == crate::transcribe_engine::VAD_FILE {
            continue;
        }
        let dest = model_file_dest(&spec, f);
        if let Ok(meta) = fs::metadata(&dest) {
            freed += meta.len();
            let _ = fs::remove_file(&dest);
        }
        let part = PathBuf::from(format!("{}.part", dest.display()));
        if let Ok(meta) = fs::metadata(&part) {
            freed += meta.len();
            let _ = fs::remove_file(&part);
        }
    }
    Ok(freed)
}

/// Lists built-in Native OS TTS voices (0 MB download, instant offline availability).
pub fn list_system_tts_voices() -> Vec<TtsVoiceInfo> {
    #[cfg(target_os = "macos")]
    {
        let mut voices = Vec::new();
        if let Ok(out) = Command::new("/usr/bin/say").args(["-v", "?"]).output() {
            if out.status.success() {
                let stdout = String::from_utf8_lossy(&out.stdout);
                for line in stdout.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    // Format: "Samantha            en_US    # Hello, my name is Samantha."
                    let before_hash = trimmed.split('#').next().unwrap_or("").trim();
                    let parts: Vec<&str> = before_hash.split_whitespace().collect();
                    if parts.len() >= 2 {
                        let lang = parts.last().copied().unwrap_or("en_US").replace('_', "-");
                        let name = parts[..parts.len() - 1].join(" ");
                        voices.push(TtsVoiceInfo {
                            id: name.clone(),
                            name,
                            language: lang,
                            engine: TtsEngineKind::System,
                            installed: true,
                            quality: "macOS System".to_string(),
                        });
                    }
                }
            }
        }
        if voices.is_empty() {
            voices.push(TtsVoiceInfo {
                id: "Samantha".to_string(),
                name: "Samantha (Default)".to_string(),
                language: "en-US".to_string(),
                engine: TtsEngineKind::System,
                installed: true,
                quality: "macOS System".to_string(),
            });
        }
        voices
    }

    #[cfg(target_os = "windows")]
    {
        let mut voices = Vec::new();
        let ps = "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | ForEach-Object { $v = $_.VoiceInfo; \"$($v.Name)|$($v.Culture.Name)\" }";
        if let Ok(out) = Command::new("powershell")
            .args(["-NoProfile", "-Command", ps])
            .output()
        {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if let Some((name, lang)) = line.trim().split_once('|') {
                        if !name.is_empty() {
                            voices.push(TtsVoiceInfo {
                                id: name.to_string(),
                                name: name.to_string(),
                                language: lang.to_string(),
                                engine: TtsEngineKind::System,
                                installed: true,
                                quality: "Windows SAPI".to_string(),
                            });
                        }
                    }
                }
            }
        }
        if voices.is_empty() {
            voices.push(TtsVoiceInfo {
                id: "default".to_string(),
                name: "Windows Default Voice".to_string(),
                language: "en-US".to_string(),
                engine: TtsEngineKind::System,
                installed: true,
                quality: "Windows SAPI".to_string(),
            });
        }
        voices
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut voices = Vec::new();
        for bin in ["espeak-ng", "espeak"] {
            if let Ok(out) = Command::new(bin).arg("--voices").output() {
                if out.status.success() {
                    for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                        let cols: Vec<&str> = line.split_whitespace().collect();
                        if cols.len() >= 4 {
                            voices.push(TtsVoiceInfo {
                                id: cols[1].to_string(),
                                name: cols[3].to_string(),
                                language: cols[1].to_string(),
                                engine: TtsEngineKind::System,
                                installed: true,
                                quality: format!("Linux {}", bin),
                            });
                        }
                    }
                    break;
                }
            }
        }
        voices
    }
}

/// Lists all available voices (Native OS voices, Kokoro-82M 53-voice studio pack, and Piper voices).
pub fn list_all_tts_voices() -> Vec<TtsVoiceInfo> {
    let mut all = list_system_tts_voices();
    let kokoro_ready = kokoro_model_files_ready() && find_kokoro_binary().is_some();
    for &(id, name, lang, _) in KOKORO_SPEAKERS {
        all.push(TtsVoiceInfo {
            id: id.to_string(),
            name: name.to_string(),
            language: lang.to_string(),
            engine: TtsEngineKind::Kokoro,
            installed: kokoro_ready,
            quality: "Kokoro-82M HD".to_string(),
        });
    }
    for m in list_ai_models(Some(AiModelCategory::Tts), false) {
        if m.spec.mode == "kokoro" {
            continue;
        }
        all.push(TtsVoiceInfo {
            id: m.spec.id,
            name: m.spec.name,
            language: m.spec.language,
            engine: TtsEngineKind::Piper,
            installed: m.installed && m.runtime_installed,
            quality: m.spec.quality,
        });
    }
    all
}

fn synthesize_system_raw(
    text: &str,
    voice_id: Option<&str>,
    speed: f64,
    raw_out: &Path,
) -> Result<String> {
    let clamped_speed = speed.clamp(0.5, 2.0);
    #[cfg(target_os = "macos")]
    {
        let rate_wpm = (180.0 * clamped_speed).round() as u32;
        let mut cmd = Command::new("/usr/bin/say");
        let used_voice = if let Some(v) = voice_id.filter(|s| !s.trim().is_empty()) {
            cmd.args(["-v", v]);
            v.to_string()
        } else {
            "System Default".to_string()
        };
        cmd.args(["-r", &rate_wpm.to_string(), "-o"])
            .arg(raw_out)
            .arg(text);
        let status = cmd
            .status()
            .map_err(|e| WandelError::InvalidSettings(format!("Failed to run macOS say: {}", e)))?;
        if !status.success() {
            return Err(WandelError::InvalidSettings(
                "macOS system speech synthesis failed. Check that the selected voice is installed."
                    .into(),
            ));
        }
        Ok(used_voice)
    }

    #[cfg(target_os = "windows")]
    {
        let rate = ((clamped_speed - 1.0) * 5.0).round().clamp(-10.0, 10.0) as i32;
        let safe_path = raw_out.to_string_lossy().replace('\'', "''");
        let voice_cmd =
            if let Some(v) = voice_id.filter(|s| !s.trim().is_empty() && *s != "default") {
                format!("$s.SelectVoice('{}');", v.replace('\'', "''"))
            } else {
                String::new()
            };
        let ps = format!(
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; {} $s.Rate = {}; $s.SetOutputToWaveFile('{}'); $t = [Console]::In.ReadToEnd(); $s.Speak($t); $s.Dispose()",
            voice_cmd, rate, safe_path
        );
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| {
                WandelError::InvalidSettings(format!("Failed to run Windows SAPI: {}", e))
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes())?;
        }
        let status = child.wait()?;
        if !status.success() {
            return Err(WandelError::InvalidSettings(
                "Windows speech synthesis failed.".into(),
            ));
        }
        Ok(voice_id.unwrap_or("Windows Default").to_string())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let wpm = (165.0 * clamped_speed).round() as u32;
        let bin = if Command::new("espeak-ng").arg("--version").output().is_ok() {
            "espeak-ng"
        } else if Command::new("espeak").arg("--version").output().is_ok() {
            "espeak"
        } else {
            return Err(WandelError::InvalidSettings(
                "No Linux system TTS binary found (install espeak-ng, or download a Neural Piper voice)."
                    .into(),
            ));
        };
        let mut cmd = Command::new(bin);
        if let Some(v) = voice_id.filter(|s| !s.trim().is_empty()) {
            cmd.args(["-v", v]);
        }
        cmd.args(["-s", &wpm.to_string(), "-w"])
            .arg(raw_out)
            .arg(text);
        let status = cmd.status()?;
        if !status.success() {
            return Err(WandelError::InvalidSettings(format!(
                "{} synthesis failed.",
                bin
            )));
        }
        Ok(voice_id.unwrap_or(bin).to_string())
    }
}

fn synthesize_kokoro_raw(text: &str, voice_id: &str, speed: f64, wav_out: &Path) -> Result<String> {
    let kokoro_bin = find_kokoro_binary().ok_or_else(|| {
        WandelError::InvalidSettings(
            "Kokoro-82M runtime is not installed yet. Download 'Kokoro-82M Studio' in the AI Models tab first."
                .into(),
        )
    })?;
    let mdir = kokoro_model_dir();
    if !kokoro_model_files_ready() {
        return Err(WandelError::InvalidSettings(
            "Kokoro-82M model pack is not downloaded yet. Download 'Kokoro-82M Studio' in the AI Models tab first."
                .into(),
        ));
    }
    let sid: u32 = KOKORO_SPEAKERS
        .iter()
        .find(|&&(id, _, _, _)| id == voice_id || id.trim_start_matches("kokoro:") == voice_id)
        .map(|&(_, _, _, s)| s)
        .or_else(|| voice_id.parse::<u32>().ok())
        .unwrap_or(0);
    let length_scale = (1.0 / speed.clamp(0.5, 2.0)).clamp(0.5, 2.0);
    let mut cmd = Command::new(&kokoro_bin);
    cmd.arg(format!(
        "--kokoro-model={}",
        mdir.join("model.onnx").display()
    ))
    .arg(format!(
        "--kokoro-voices={}",
        mdir.join("voices.bin").display()
    ))
    .arg(format!(
        "--kokoro-tokens={}",
        mdir.join("tokens.txt").display()
    ))
    .arg(format!(
        "--kokoro-data-dir={}",
        mdir.join("espeak-ng-data").display()
    ))
    .arg(format!("--sid={}", sid))
    .arg(format!("--kokoro-length-scale={:.3}", length_scale))
    .arg(format!("--output-filename={}", wav_out.display()));

    let mut lexicons = Vec::new();
    for lex in ["lexicon-us-en.txt", "lexicon-zh.txt"] {
        let lp = mdir.join(lex);
        if lp.is_file() {
            lexicons.push(lp.to_string_lossy().into_owned());
        }
    }
    if !lexicons.is_empty() {
        cmd.arg(format!("--kokoro-lexicon={}", lexicons.join(",")));
    }
    let dict_dir = mdir.join("dict");
    if dict_dir.is_dir() {
        cmd.arg(format!("--kokoro-dict-dir={}", dict_dir.display()));
    }
    cmd.arg(text);

    #[cfg(unix)]
    if let Some(lib_dir) = kokoro_bin
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("lib"))
    {
        if lib_dir.is_dir() {
            #[cfg(target_os = "macos")]
            cmd.env("DYLD_LIBRARY_PATH", &lib_dir);
            #[cfg(not(target_os = "macos"))]
            cmd.env("LD_LIBRARY_PATH", &lib_dir);
        }
    }

    let output = cmd.output().map_err(|e| {
        WandelError::InvalidSettings(format!("Failed to launch Kokoro runtime: {}", e))
    })?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(WandelError::InvalidSettings(format!(
            "Kokoro-82M synthesis failed: {}",
            err.trim()
        )));
    }
    let display_voice = KOKORO_SPEAKERS
        .iter()
        .find(|&&(_, _, _, s)| s == sid)
        .map(|&(_, name, _, _)| name.to_string())
        .unwrap_or_else(|| format!("Kokoro #{}", sid));
    Ok(display_voice)
}

fn synthesize_piper_raw(text: &str, voice_id: &str, speed: f64, wav_out: &Path) -> Result<String> {
    let piper_bin = find_piper_binary().ok_or_else(|| {
        WandelError::InvalidSettings(
            "Piper neural runtime is not installed yet. Download a neural voice in the TTS Model Manager first."
                .into(),
        )
    })?;
    let model_path = ai_models_dir(AiModelCategory::Tts)
        .join("piper")
        .join(format!("{}.onnx", voice_id));
    if !model_path.is_file() {
        return Err(WandelError::InvalidSettings(format!(
            "Neural voice '{}' is not downloaded yet. Download it in the TTS Model Manager first.",
            voice_id
        )));
    }
    let length_scale = (1.0 / speed.clamp(0.5, 2.0)).clamp(0.5, 2.0);
    let mut child = Command::new(&piper_bin)
        .arg("--model")
        .arg(&model_path)
        .arg("--length_scale")
        .arg(format!("{:.3}", length_scale))
        .arg("--output_file")
        .arg(wav_out)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            WandelError::InvalidSettings(format!("Failed to launch Piper runtime: {}", e))
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
        stdin.write_all(b"\n")?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(WandelError::InvalidSettings(format!(
            "Piper synthesis failed: {}",
            err.trim()
        )));
    }
    Ok(voice_id.to_string())
}

fn probe_duration_secs(media_path: &Path, ffprobe_path: Option<&Path>) -> f64 {
    let Some(ffprobe) = ffprobe_path else {
        return 0.0;
    };
    let Ok(out) = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(media_path)
        .output()
    else {
        return 0.0;
    };
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
}

/// Synthesizes text to speech offline, masters via FFmpeg (format, pitch, loudness, Wandel branding),
/// and optionally writes a calibrated `.srt` subtitle file.
pub fn synthesize_tts(
    opts: &TtsOptions,
    output_path: &Path,
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
) -> Result<TtsResult> {
    let clean_text = opts.text.trim();
    if clean_text.is_empty() {
        return Err(WandelError::InvalidSettings(
            "Please enter some text before synthesizing speech.".into(),
        ));
    }

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_dir = std::env::temp_dir().join(format!(
        "wandel_tts_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&tmp_dir)?;

    // Determine engine: Auto matches Kokoro -> Piper -> System based on selected voice
    let resolved_engine = match opts.engine {
        TtsEngineKind::Kokoro => TtsEngineKind::Kokoro,
        TtsEngineKind::Piper => TtsEngineKind::Piper,
        TtsEngineKind::System => TtsEngineKind::System,
        TtsEngineKind::Auto => {
            if let Some(vid) = opts.voice_id.as_deref() {
                if vid.starts_with("kokoro:")
                    && kokoro_model_files_ready()
                    && find_kokoro_binary().is_some()
                {
                    TtsEngineKind::Kokoro
                } else if ai_models_dir(AiModelCategory::Tts)
                    .join("piper")
                    .join(format!("{}.onnx", vid))
                    .is_file()
                    && find_piper_binary().is_some()
                {
                    TtsEngineKind::Piper
                } else {
                    TtsEngineKind::System
                }
            } else {
                TtsEngineKind::System
            }
        }
    };

    let raw_path = if resolved_engine != TtsEngineKind::System || !cfg!(target_os = "macos") {
        tmp_dir.join("raw.wav")
    } else {
        tmp_dir.join("raw.aiff")
    };

    let (engine_used, voice_used) = match resolved_engine {
        TtsEngineKind::Kokoro => {
            let vid = opts
                .voice_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("kokoro:af_heart");
            let used = synthesize_kokoro_raw(clean_text, vid, opts.speed, &raw_path)?;
            ("kokoro".to_string(), used)
        }
        TtsEngineKind::Piper => {
            let vid = opts
                .voice_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("en_US-amy-medium");
            let used = synthesize_piper_raw(clean_text, vid, opts.speed, &raw_path)?;
            ("piper".to_string(), used)
        }
        _ => {
            let used =
                synthesize_system_raw(clean_text, opts.voice_id.as_deref(), opts.speed, &raw_path)?;
            ("system".to_string(), used)
        }
    };

    // Build FFmpeg mastering filter chain (pitch shift + EBU R128 loudness normalization)
    let mut afilters: Vec<String> = Vec::new();
    if opts.pitch_semitones.abs() > 0.05 {
        let factor = 2.0_f64.powf(opts.pitch_semitones.clamp(-12.0, 12.0) / 12.0);
        let inv = (1.0 / factor).clamp(0.5, 2.0);
        afilters.push(format!(
            "asetrate=44100*{:.5},aresample=44100,atempo={:.5}",
            factor, inv
        ));
    }
    if opts.normalize_lufs {
        afilters.push("loudnorm=I=-16:TP=-1.5:LRA=11".to_string());
    }

    let mut ff = Command::new(ffmpeg_path);
    ff.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(&raw_path);
    if !afilters.is_empty() {
        ff.args(["-af", &afilters.join(",")]);
    }
    ff.args(["-ar", "44100", "-ac", "2"]);

    match opts.format {
        TtsAudioFormat::Mp3 => {
            ff.args(["-c:a", "libmp3lame", "-b:a", "192k"]);
        }
        TtsAudioFormat::Wav => {
            ff.args(["-c:a", "pcm_s16le"]);
        }
        TtsAudioFormat::M4a => {
            ff.args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]);
        }
        TtsAudioFormat::Flac => {
            ff.args(["-c:a", "flac"]);
        }
        TtsAudioFormat::Ogg => {
            ff.args(["-c:a", "libvorbis", "-q:a", "5"]);
        }
    }

    // Apply Wandel branding & custom metadata tags
    if opts.branding.embed_wandel_branding {
        let brand = if opts.branding.creator_name.trim().is_empty() {
            "Wandel"
        } else {
            opts.branding.creator_name.trim()
        };
        let copy = if opts.branding.copyright.trim().is_empty() {
            format!("© {}", brand)
        } else {
            opts.branding.copyright.trim().to_string()
        };
        ff.args([
            "-metadata",
            &format!("artist={}", brand),
            "-metadata",
            &format!("copyright={}", copy),
            "-metadata",
            &format!("encoded_by={}", brand),
        ]);
    }
    for tag in &opts.branding.custom_tags {
        let k = tag.key.trim();
        let v = tag.value.trim();
        if !k.is_empty() && !v.is_empty() {
            ff.args(["-metadata", &format!("{}={}", k, v)]);
        }
    }

    ff.arg(output_path);
    let st = ff
        .output()
        .map_err(|e| WandelError::InvalidSettings(format!("FFmpeg TTS mastering failed: {}", e)))?;
    let _ = fs::remove_dir_all(&tmp_dir);

    if !st.status.success() {
        return Err(WandelError::InvalidSettings(format!(
            "FFmpeg TTS encode failed: {}",
            String::from_utf8_lossy(&st.stderr).trim()
        )));
    }

    let output_bytes = fs::metadata(output_path).map(|m| m.len()).unwrap_or(0);
    let mut duration_secs = probe_duration_secs(output_path, ffprobe_path);
    if duration_secs <= 0.05 {
        let word_count = clean_text.split_whitespace().count().max(1) as f64;
        duration_secs = (word_count / (2.6 * opts.speed.clamp(0.5, 2.0))).max(0.5);
    }

    let srt_path = if opts.generate_srt {
        let srt_file = output_path.with_extension("srt");
        let cues = generate_srt_from_text(clean_text, duration_secs, 32);
        fs::write(&srt_file, format_srt(&cues))?;
        Some(srt_file.to_string_lossy().into_owned())
    } else {
        None
    };

    Ok(TtsResult {
        output_path: output_path.to_string_lossy().into_owned(),
        srt_path,
        duration_secs,
        output_bytes,
        engine_used,
        voice_used,
    })
}

/// Extracts text from a PDF and synthesizes an offline audiobook (plus optional `.srt` captions).
pub fn pdf_to_audiobook(
    pdf_path: &Path,
    mut opts: TtsOptions,
    output_path: &Path,
    ffmpeg_path: &Path,
    ffprobe_path: Option<&Path>,
) -> Result<TtsResult> {
    let pages = extract_pdf_text(pdf_path)?;
    let combined = pages
        .into_iter()
        .map(|(_, text)| text.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if combined.is_empty() {
        return Err(WandelError::InvalidSettings(
            "No readable text was found in this PDF (scanned image-only PDFs have no embedded text)."
                .into(),
        ));
    }
    opts.text = combined;
    synthesize_tts(&opts, output_path, ffmpeg_path, ffprobe_path)
}
