use std::path::PathBuf;
use vf_core::{ExportFormat, ModelId};

pub const USAGE: &str = "usage: voiceflow [ptt start|stop|toggle|cancel] [doctor [--json]]
       voiceflow transcribe <file> [--format txt|srt|md|json] [--model <id>] [--out <path>]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PttAction {
    Start,
    Stop,
    Toggle,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    Gui,
    /// `audio_file` is only accepted with the `e2e` feature.
    Ptt {
        action: PttAction,
        audio_file: Option<PathBuf>,
    },
    Doctor {
        json: bool,
    },
    SttWorker,
    /// Headless: decodes `file`, transcribes it with `model` (else the stored `stt.model`) and prints `format`.
    Transcribe {
        file: PathBuf,
        format: ExportFormat,
        model: Option<ModelId>,
        out: Option<PathBuf>,
    },
    /// `voiceflow e2e call <command> '<json args>' --out <file>`: forwarded to the running instance, which runs the
    /// command's handler and writes `{"ok": ..}` or `{"err": ..}` to `out`.
    #[cfg(feature = "e2e")]
    E2eCall {
        command: String,
        args: String,
        out: PathBuf,
    },
}

pub fn parse(args: &[String]) -> Result<Cli, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => Ok(Cli::Gui),
        ["stt-worker"] => Ok(Cli::SttWorker),
        ["doctor"] => Ok(Cli::Doctor { json: false }),
        ["doctor", "--json"] => Ok(Cli::Doctor { json: true }),
        ["transcribe", rest @ ..] => parse_transcribe(rest),
        ["ptt", action, rest @ ..] => {
            let action = match *action {
                "start" => PttAction::Start,
                "stop" => PttAction::Stop,
                "toggle" => PttAction::Toggle,
                "cancel" => PttAction::Cancel,
                other => return Err(format!("unknown ptt action '{other}'")),
            };
            let audio_file = match rest {
                [] => None,
                ["--audio-file", path] if cfg!(feature = "e2e") && action == PttAction::Start => {
                    Some(PathBuf::from(path))
                }
                _ => return Err(format!("unexpected arguments: {}", rest.join(" "))),
            };
            Ok(Cli::Ptt { action, audio_file })
        }
        #[cfg(feature = "e2e")]
        ["e2e", "call", command, json, "--out", out] => {
            Ok(Cli::E2eCall { command: command.to_string(), args: json.to_string(), out: PathBuf::from(out) })
        }
        _ => Err(format!("unknown command: {}", args.join(" "))),
    }
}

fn parse_transcribe(args: &[&str]) -> Result<Cli, String> {
    let (mut file, mut format, mut model, mut out) = (None, ExportFormat::Txt, None, None);
    let mut it = args.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().copied().ok_or_else(|| format!("{arg} needs a value"));
        match arg {
            "--format" => {
                format = match value()? {
                    "txt" => ExportFormat::Txt,
                    "srt" => ExportFormat::Srt,
                    "md" => ExportFormat::Md,
                    "json" => ExportFormat::Json,
                    other => return Err(format!("unknown format '{other}' (txt, srt, md or json)")),
                }
            }
            "--model" => model = Some(ModelId(value()?.to_string())),
            "--out" => out = Some(PathBuf::from(value()?)),
            flag if flag.starts_with("--") => return Err(format!("unknown option '{flag}'")),
            path if file.is_none() => file = Some(PathBuf::from(path)),
            extra => return Err(format!("unexpected argument '{extra}'")),
        }
    }
    let file = file.ok_or("transcribe needs a file")?;
    Ok(Cli::Transcribe { file, format, model, out })
}

/// The argv a second instance forwards, minus the executable path.
pub fn parse_forwarded(argv: &[String]) -> Result<Cli, String> {
    parse(argv.get(1..).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<Cli, String> {
        parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn parses_every_subcommand() {
        assert_eq!(p(""), Ok(Cli::Gui));
        assert_eq!(p("stt-worker"), Ok(Cli::SttWorker));
        assert_eq!(p("doctor"), Ok(Cli::Doctor { json: false }));
        assert_eq!(p("doctor --json"), Ok(Cli::Doctor { json: true }));
        for (s, a) in [
            ("start", PttAction::Start),
            ("stop", PttAction::Stop),
            ("toggle", PttAction::Toggle),
            ("cancel", PttAction::Cancel),
        ] {
            assert_eq!(p(&format!("ptt {s}")), Ok(Cli::Ptt { action: a, audio_file: None }));
        }
        assert!(p("ptt jump").is_err());
        assert!(p("bogus").is_err());
    }

    #[test]
    fn parses_transcribe() {
        assert_eq!(
            p("transcribe talk.m4a"),
            Ok(Cli::Transcribe { file: "talk.m4a".into(), format: ExportFormat::Txt, model: None, out: None })
        );
        assert_eq!(
            p("transcribe --format srt talk.m4a --model whisper-base-q8 --out /tmp/t.srt"),
            Ok(Cli::Transcribe {
                file: "talk.m4a".into(),
                format: ExportFormat::Srt,
                model: Some(ModelId("whisper-base-q8".into())),
                out: Some("/tmp/t.srt".into()),
            })
        );
        for (f, want) in [("md", ExportFormat::Md), ("json", ExportFormat::Json), ("txt", ExportFormat::Txt)] {
            assert!(
                matches!(p(&format!("transcribe a.mp3 --format {f}")), Ok(Cli::Transcribe { format, .. }) if format == want)
            );
        }
        assert!(p("transcribe a.mp3 --format docx").is_err());
        assert!(p("transcribe a.mp3 --format").is_err());
        assert!(p("transcribe").is_err());
        assert!(p("transcribe a.mp3 b.mp3").is_err());
        assert!(p("transcribe a.mp3 --speed 2").is_err());
    }

    #[test]
    fn audio_file_needs_the_e2e_feature() {
        let r = p("ptt start --audio-file /tmp/a.wav");
        if cfg!(feature = "e2e") {
            assert_eq!(r, Ok(Cli::Ptt { action: PttAction::Start, audio_file: Some(PathBuf::from("/tmp/a.wav")) }));
        } else {
            assert!(r.is_err());
        }
    }

    #[test]
    fn forwarded_argv_drops_the_executable() {
        let argv = vec!["/usr/bin/voiceflow".to_string(), "ptt".into(), "stop".into()];
        assert_eq!(parse_forwarded(&argv), Ok(Cli::Ptt { action: PttAction::Stop, audio_file: None }));
    }
}
