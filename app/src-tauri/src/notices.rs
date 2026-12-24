//! What the user is told about their files after a start, one plain sentence each. The dashboard shows them.

use vf_core::Profile;
use vf_store::{Store, Trouble};

/// `lost`: the settings that could not be read (`Settings::read`).
pub fn at_start(profile: &Profile, store: &Store, trouble: Option<&Trouble>, lost: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(trouble.map(|t| history(t, profile)));
    if !lost.is_empty() {
        out.push(settings(lost));
    }
    let empty = store.last_dictation().is_ok_and(|d| d.is_none());
    if trouble.is_none() && empty && profile.beside_release() {
        out.push(
            "This is a development build with a history of its own, so it starts empty; your VoiceFlow history is untouched."
                .into(),
        );
    }
    out
}

fn history(t: &Trouble, profile: &Profile) -> String {
    match t {
        Trouble::Newer => {
            "Your history is from a newer VoiceFlow and comes back when you update; what you dictate until \
             then is added to it."
                .into()
        }
        Trouble::NotMigrated => {
            "VoiceFlow couldn't bring your history up to date, so it left it as it was and tries again \
             at the next start."
                .into()
        }
        Trouble::Closed => "VoiceFlow can't open your history, so it left it as it was and tries again at the next \
             start."
            .into(),
        Trouble::Damaged { kept } => {
            format!(
                "Your history file is damaged, so VoiceFlow kept it as {kept} and saved what it could read in a new one."
            )
        }
        Trouble::ReadOnly => format!(
            "VoiceFlow can't write to {}, so nothing you dictate is saved until that is fixed.",
            profile.data_dir.display()
        ),
    }
}

fn settings(lost: &[String]) -> String {
    let mut names: Vec<String> = Vec::new();
    for path in lost {
        let name = name(path);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if lost.iter().any(String::is_empty) {
        return "VoiceFlow couldn't read your settings, so they are back to the usual ones.".into();
    }
    let last = names.pop().unwrap_or_default();
    if names.is_empty() {
        return format!("VoiceFlow couldn't read your setting for {last}, so it is back to the usual one.");
    }
    let rest = names.join(", ");
    format!("VoiceFlow couldn't read your settings for {rest} and {last}, so they are back to the usual ones.")
}

/// What Settings calls the field.
fn name(path: &str) -> String {
    let (section, field) = path.split_once('.').unwrap_or((path, ""));
    match (section, field) {
        ("hotkeys", "hold" | "toggle") => "the talk key",
        ("hotkeys", _) => "your keys",
        ("audio", "input") => "the microphone",
        ("stt", "language" | "alt_language") => "the language",
        ("stt", "model") => "the speech model",
        ("text", f) if f.starts_with("cleanup") => "rewriting with AI",
        ("output", "per_app") => "apps that need something different",
        ("ui", "theme") => "the look",
        ("ui", "overlay") => "the pill",
        ("history", "retention") => "how long dictations are kept",
        ("history", "keep_audio") => "keeping recordings",
        ("general", "offline") => "staying offline",
        ("general", "launch_at_login") => "starting when you log in",
        ("meetings", _) => "meetings",
        (section, "") => section,
        (_, field) => return field.replace(['_', '.'], " "),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_one_plain_sentence() {
        let kept = "voiceflow-damaged-1.db".to_string();
        let mut all: Vec<String> =
            [Trouble::Newer, Trouble::NotMigrated, Trouble::Closed, Trouble::Damaged { kept }, Trouble::ReadOnly]
                .iter()
                .map(|t| history(t, Profile::current()))
                .collect();
        let lost = |paths: &[&str]| settings(&paths.iter().map(|p| p.to_string()).collect::<Vec<_>>());
        all.extend([
            lost(&[""]),
            lost(&["ui.theme"]),
            lost(&["stt.language", "stt.alt_language", "ui.reduced_motion"]),
        ]);
        for s in &all {
            assert!(s.ends_with('.') && !s.contains(". ") && !s.contains('\u{2014}') && !s.contains("  "), "{s}");
        }
        assert!(all.last().unwrap().contains("settings for the language and reduced motion, so they are"), "{all:?}");
    }
}
