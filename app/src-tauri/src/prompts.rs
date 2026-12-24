//! Cleanup prompt files: VoiceFlow's own format and Handy's `LLMPrompt` array.

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use vf_core::{CleanupPrompt, MAX_PROMPT_CHARS};

pub const FORMAT_VERSION: u32 = 1;
/// Larger files are not prompt files.
pub const MAX_FILE_BYTES: u64 = 1 << 20;

#[derive(Serialize, Deserialize)]
struct PromptFile {
    voiceflow_prompts: u32,
    prompts: Vec<FilePrompt>,
}

#[derive(Serialize, Deserialize)]
struct FilePrompt {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    /// `template` in our files, `prompt` in Handy's.
    #[serde(alias = "prompt")]
    template: String,
}

#[allow(clippy::expect_used, reason = "a struct of strings and an integer always serializes")]
pub fn serialize(prompts: &[CleanupPrompt]) -> String {
    let file = PromptFile {
        voiceflow_prompts: FORMAT_VERSION,
        prompts: prompts
            .iter()
            .map(|p| FilePrompt { id: p.id.clone(), name: p.name.clone(), template: p.template.clone() })
            .collect(),
    };
    serde_json::to_string_pretty(&file).expect("prompt file serializes")
}

/// Parses our format or a bare array of Handy prompts. Rejects empty or oversized templates.
pub fn parse(json: &str) -> anyhow::Result<Vec<CleanupPrompt>> {
    let value: serde_json::Value = serde_json::from_str(json).context("not a JSON file")?;
    let raw: Vec<FilePrompt> = if value.is_array() {
        serde_json::from_value(value).context("not a list of prompts with id, name and prompt")?
    } else {
        match value.get("voiceflow_prompts").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(FORMAT_VERSION) => {}
            Some(v) => bail!("unsupported prompt file version {v}"),
            None => bail!("not a VoiceFlow or Handy prompt file"),
        }
        serde_json::from_value::<PromptFile>(value).context("malformed prompt file")?.prompts
    };
    if raw.is_empty() {
        bail!("the file has no prompts");
    }
    raw.into_iter()
        .map(|p| {
            let name = if p.name.trim().is_empty() { p.id.trim().to_owned() } else { p.name.trim().to_owned() };
            let id = if p.id.trim().is_empty() { slug(&name) } else { p.id.trim().to_owned() };
            if p.template.trim().is_empty() {
                bail!("prompt '{name}' is empty");
            }
            if p.template.chars().count() > MAX_PROMPT_CHARS {
                bail!("prompt '{name}' is longer than {MAX_PROMPT_CHARS} characters");
            }
            let id = if id.is_empty() { "prompt".to_owned() } else { id };
            let name = if name.is_empty() { id.clone() } else { name };
            Ok(CleanupPrompt { id, name, template: p.template })
        })
        .collect()
}

/// Appends `imported` to `existing`. Exact duplicates are skipped; an id already taken by a different prompt gets
/// a numeric suffix, so importing never overwrites the user's prompts.
pub fn merge(existing: &[CleanupPrompt], imported: Vec<CleanupPrompt>) -> Vec<CleanupPrompt> {
    let mut out = existing.to_vec();
    for mut p in imported {
        if out.iter().any(|q| q.id == p.id && q.template == p.template) {
            continue;
        }
        if out.iter().any(|q| q.id == p.id) {
            let base = p.id.clone();
            #[allow(clippy::unwrap_used, reason = "the range is unbounded, so find always returns an id")]
            let free = (2..).map(|n| format!("{base}-{n}")).find(|id| !out.iter().any(|q| &q.id == id)).unwrap();
            p.id = free;
        }
        out.push(p);
    }
    out
}

fn slug(name: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
}

pub fn read_file(path: &std::path::Path) -> anyhow::Result<Vec<CleanupPrompt>> {
    let len = std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?.len();
    if len > MAX_FILE_BYTES {
        bail!("{} is too large for a prompt file", path.display());
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text)
}

pub fn write_file(path: &std::path::Path, prompts: &[CleanupPrompt]) -> anyhow::Result<u32> {
    std::fs::write(path, serialize(prompts)).with_context(|| format!("writing {}", path.display()))?;
    Ok(prompts.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str, template: &str) -> CleanupPrompt {
        CleanupPrompt { id: id.into(), name: id.to_uppercase(), template: template.into() }
    }

    #[test]
    fn imports_handy_array() {
        let json = r#"[
            {"id":"default_improve_transcriptions","name":"Improve Transcriptions","prompt":"Clean this:\n${output}"},
            {"id":"","name":"Slack Tone","prompt":"Casual: ${output}"}
        ]"#;
        let got = parse(json).unwrap();
        assert_eq!(
            got,
            vec![
                CleanupPrompt {
                    id: "default_improve_transcriptions".into(),
                    name: "Improve Transcriptions".into(),
                    template: "Clean this:\n${output}".into()
                },
                CleanupPrompt {
                    id: "slack-tone".into(),
                    name: "Slack Tone".into(),
                    template: "Casual: ${output}".into()
                },
            ]
        );
    }

    #[test]
    fn imports_own_format() {
        let json = r#"{"voiceflow_prompts":1,"prompts":[{"id":"email","name":"Email","template":"Email: ${output}"}]}"#;
        assert_eq!(
            parse(json).unwrap(),
            vec![CleanupPrompt { name: "Email".into(), ..p("email", "Email: ${output}") }]
        );
    }

    #[test]
    fn export_then_import_round_trips() {
        let prompts = vec![p("email", "Email ${output}"), p("commit", "Commit message for ${app}\n\"quoted\"")];
        assert_eq!(parse(&serialize(&prompts)).unwrap(), prompts);
        let dir = std::env::temp_dir().join(format!("vf-prompts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prompts.json");
        assert_eq!(write_file(&path, &prompts).unwrap(), 2);
        assert_eq!(read_file(&path).unwrap(), prompts);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_unknown_version() {
        let e = parse(r#"{"voiceflow_prompts":2,"prompts":[]}"#).unwrap_err();
        assert!(e.to_string().contains("version 2"), "{e}");
        assert!(parse(r#"{"prompts":[]}"#).is_err());
        assert!(parse("not json").is_err());
        assert!(parse("[]").is_err());
        assert!(parse(r#"[{"id":"a","name":"A","prompt":"  "}]"#).is_err());
        let long = format!(r#"[{{"id":"a","name":"A","prompt":"{}"}}]"#, "x".repeat(MAX_PROMPT_CHARS + 1));
        assert!(parse(&long).is_err());
    }

    #[test]
    fn merge_skips_duplicates_and_renames_clashes() {
        let existing = vec![p("email", "Email ${output}")];
        let got = merge(&existing, vec![p("email", "Email ${output}"), p("email", "Other"), p("slack", "S")]);
        let ids: Vec<&str> = got.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["email", "email-2", "slack"]);
        assert_eq!(got[0], existing[0]);
    }
}
