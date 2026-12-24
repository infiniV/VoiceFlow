//! The catalog says what each model can do; the runtime decides. Loads every catalog model found next to
//! `$VF_AGENT_SPEECH_MODEL` and compares. Without that variable there is no model to ask, and nothing is checked.
#![allow(clippy::print_stdout, reason = "says which models it compared")]
use std::path::PathBuf;
use transcribe_cpp::{Backend, Feature, Model, ModelOptions, TimestampKind};
use vf_core::ModelFamily;

#[test]
fn catalog_flags_match_the_runtime() {
    let Some(model) = std::env::var_os("VF_AGENT_SPEECH_MODEL").map(PathBuf::from) else {
        println!("VF_AGENT_SPEECH_MODEL is not set: nothing compared");
        return;
    };
    let dir = model.parent().unwrap();
    let mut compared = 0;
    transcribe_cpp::init_backends_default().unwrap();
    for spec in vf_stt::catalog::catalog().into_iter().filter(|m| m.family != ModelFamily::Vad) {
        let path = dir.join(&spec.file);
        if !path.is_file() {
            continue;
        }
        let model = Model::load_with(&path, &ModelOptions { backend: Backend::Cpu, ..Default::default() }).unwrap();
        let words =
            matches!(model.capabilities().unwrap().max_timestamp_kind, TimestampKind::Word | TimestampKind::Token);
        assert_eq!(spec.word_timestamps, words, "{}: word_timestamps", spec.id.0);
        assert_eq!(spec.vocabulary, model.supports(Feature::Vocabulary), "{}: vocabulary", spec.id.0);
        println!("{} matches", spec.id.0);
        compared += 1;
    }
    assert!(compared > 0, "no catalog model in {}", dir.display());
}
