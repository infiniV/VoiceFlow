//! Live checks outside the test suite.
//!
//! `cargo run -p vf-llm --example live -- cleanup <base_url> <model> <text>`: cleanup against a keyless
//! OpenAI-compatible server (Ollama, LM Studio), printing the request latency and the result.
//! `cargo run -p vf-llm --example live -- keyring`: set, read and delete a throwaway `provider:vf-llm-selftest` entry
//! in the OS keyring.

use std::time::Instant;
use vf_core::ProviderId;
use vf_llm::{CleanupCtx, OpenAiCompatible};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("cleanup") if args.len() >= 4 => {
            let llm = OpenAiCompatible::new(&args[1], None, &args[2]);
            let text = args[3..].join(" ");
            let ms = vf_llm::probe_latency(&llm).await?;
            println!("probe_latency_ms={ms}");
            let start = Instant::now();
            let out = vf_llm::cleanup(&llm, &text, &CleanupCtx::default()).await;
            println!("cleanup_ms={}", start.elapsed().as_millis());
            println!("input={text:?}");
            match out {
                Ok(s) => println!("output={s:?}"),
                Err(e) => println!("error={e:#}"),
            }
        }
        Some("keyring") => {
            let id = ProviderId("vf-llm-selftest".into());
            vf_llm::secrets::set(&id, "selftest-value")?;
            let read = vf_llm::secrets::get(&id)?;
            vf_llm::secrets::delete(&id)?;
            let after = vf_llm::secrets::get(&id)?;
            println!("read_back_ok={} deleted_ok={}", read.as_deref() == Some("selftest-value"), after.is_none());
            println!("fallback_file_exists={}", vf_llm::secrets::fallback_path().exists());
        }
        _ => anyhow::bail!("usage: live cleanup <base_url> <model> <text> | live keyring"),
    }
    Ok(())
}
