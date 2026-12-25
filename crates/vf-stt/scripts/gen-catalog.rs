//! Regenerates `catalog.json` from the Hugging Face API: sizes, sha256 and commit-pinned URLs.
//!
//!     cargo run -p vf-stt --example gen-catalog
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]
use anyhow::{Context, bail};
use serde_json::Value;
use vf_core::{ModelFamily, ModelId, ModelRole, ModelSpec};

struct Entry {
    id: &'static str,
    name: &'static str,
    repo: &'static str,
    file: &'static str,
    family: ModelFamily,
    role: ModelRole,
    vocabulary: bool,
    word_timestamps: bool,
    gpu_recommended: bool,
}

const MIRROR: &str = "https://hf-mirror.com";

/// `vocabulary` and `word_timestamps` say what the runtime does with each family; `tests/catalog_runtime.rs` asks it.
const ENTRIES: &[Entry] = &[
    Entry {
        id: "cohere-2-nano-q8",
        name: "Cohere Transcribe 2 Nano",
        repo: "handy-computer/cohere-transcribe-2.0-nano-gguf",
        file: "cohere-transcribe-2.0-nano-Q8_0.gguf",
        family: ModelFamily::CohereTranscribe,
        role: ModelRole::Default,
        vocabulary: false,
        word_timestamps: true,
        gpu_recommended: false,
    },
    Entry {
        id: "cohere-2-nano-q4",
        name: "Cohere Transcribe 2 Nano (small)",
        repo: "handy-computer/cohere-transcribe-2.0-nano-gguf",
        file: "cohere-transcribe-2.0-nano-Q4_K_M.gguf",
        family: ModelFamily::CohereTranscribe,
        role: ModelRole::LowRam,
        vocabulary: false,
        word_timestamps: true,
        gpu_recommended: false,
    },
    Entry {
        id: "parakeet-v3-q8",
        name: "Parakeet TDT 0.6B v3",
        repo: "handy-computer/parakeet-tdt-0.6b-v3-gguf",
        file: "parakeet-tdt-0.6b-v3-Q8_0.gguf",
        family: ModelFamily::Parakeet,
        role: ModelRole::Dictionary,
        vocabulary: true,
        word_timestamps: true,
        gpu_recommended: false,
    },
    Entry {
        id: "parakeet-110m-q8",
        name: "Parakeet TDT-CTC 110M",
        repo: "handy-computer/parakeet-tdt_ctc-110m-gguf",
        file: "parakeet-tdt_ctc-110m-Q8_0.gguf",
        family: ModelFamily::Parakeet,
        role: ModelRole::LowEnd,
        vocabulary: true,
        word_timestamps: true,
        gpu_recommended: false,
    },
    Entry {
        id: "cohere-2-q4",
        name: "Cohere Transcribe 2",
        repo: "handy-computer/cohere-transcribe-2.0-gguf",
        file: "cohere-transcribe-2.0-Q4_K_M.gguf",
        family: ModelFamily::CohereTranscribe,
        role: ModelRole::Accurate,
        vocabulary: false,
        word_timestamps: true,
        gpu_recommended: true,
    },
    Entry {
        id: "whisper-turbo-q4",
        name: "Whisper large-v3-turbo",
        repo: "handy-computer/whisper-large-v3-turbo-gguf",
        file: "whisper-large-v3-turbo-Q4_K_M.gguf",
        family: ModelFamily::Whisper,
        role: ModelRole::Multilingual,
        vocabulary: true,
        word_timestamps: false,
        gpu_recommended: false,
    },
    Entry {
        id: "parakeet-unified-en-q8",
        name: "Parakeet Unified EN 0.6B",
        repo: "handy-computer/parakeet-unified-en-0.6b-gguf",
        file: "parakeet-unified-en-0.6b-Q8_0.gguf",
        family: ModelFamily::Parakeet,
        role: ModelRole::Accurate,
        vocabulary: true,
        word_timestamps: true,
        gpu_recommended: false,
    },
    Entry {
        id: "qwen3-asr-0.6b-q8",
        name: "Qwen3-ASR 0.6B",
        repo: "handy-computer/Qwen3-ASR-0.6B-gguf",
        file: "Qwen3-ASR-0.6B-Q8_0.gguf",
        family: ModelFamily::Qwen3Asr,
        role: ModelRole::Multilingual,
        vocabulary: true,
        word_timestamps: false,
        gpu_recommended: false,
    },
    Entry {
        id: "qwen3-asr-1.7b-q4",
        name: "Qwen3-ASR 1.7B",
        repo: "handy-computer/Qwen3-ASR-1.7B-gguf",
        file: "Qwen3-ASR-1.7B-Q4_K_M.gguf",
        family: ModelFamily::Qwen3Asr,
        role: ModelRole::Accurate,
        vocabulary: true,
        word_timestamps: false,
        gpu_recommended: true,
    },
    Entry {
        id: "gigaam-v4-q8",
        name: "GigaAM v4 (Russian)",
        repo: "handy-computer/gigaam-v4-e2e-rnnt-gguf",
        file: "gigaam-v4-e2e-rnnt-Q8_0.gguf",
        family: ModelFamily::GigaAm,
        role: ModelRole::Multilingual,
        vocabulary: false,
        word_timestamps: true,
        gpu_recommended: false,
    },
    Entry {
        id: "silero-vad",
        name: "Silero VAD v6.2",
        repo: "handy-computer/silero-vad-v6.2-gguf",
        file: "silero-vad-v6.2-F32.gguf",
        family: ModelFamily::Vad,
        role: ModelRole::Aux,
        vocabulary: false,
        word_timestamps: false,
        gpu_recommended: false,
    },
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let http = reqwest::Client::builder().user_agent("voiceflow-gen-catalog").build()?;
    let mut out = Vec::new();
    for e in ENTRIES {
        let api = format!("https://huggingface.co/api/models/{}?blobs=true", e.repo);
        let body = http.get(&api).send().await?.error_for_status()?.text().await?;
        let meta: Value = serde_json::from_str(&body)?;
        let commit = meta["sha"].as_str().context("repo sha")?;
        let sib = meta["siblings"]
            .as_array()
            .context("siblings")?
            .iter()
            .find(|s| s["rfilename"] == e.file)
            .with_context(|| format!("{} not in {}", e.file, e.repo))?;
        let bytes = sib["size"].as_u64().context("size")?;
        let sha256 = sib["lfs"]["sha256"].as_str().context("lfs sha256")?.to_string();
        if sha256.len() != 64 {
            bail!("bad sha256 for {}", e.file);
        }
        let languages = meta["cardData"]["language"]
            .as_array()
            .map(|a| a.iter().filter_map(|l| l.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let path = format!("{}/resolve/{commit}/{}", e.repo, e.file);
        out.push(ModelSpec {
            id: ModelId(e.id.into()),
            name: e.name.into(),
            family: e.family,
            file: e.file.into(),
            url: format!("https://huggingface.co/{path}"),
            mirror: Some(format!("{MIRROR}/{path}")),
            bytes,
            sha256,
            languages,
            vocabulary: e.vocabulary,
            word_timestamps: e.word_timestamps,
            role: e.role,
            gpu_recommended: e.gpu_recommended,
        });
        eprintln!("{:<18} {:>11} bytes  {}", e.id, bytes, e.file);
    }
    let dest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog.json");
    std::fs::write(&dest, serde_json::to_string_pretty(&out)? + "\n")?;
    eprintln!("wrote {}", dest.display());
    Ok(())
}
