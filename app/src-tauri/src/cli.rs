use std::path::PathBuf;
use vf_core::{ExportFormat, ModelId};

pub const USAGE: &str = "usage: voiceflow [ptt start|stop|toggle|cancel] [doctor [--json]]
       voiceflow transcribe <file> [--format txt|srt|md|json] [--model <id>] [--out <path>]
  e2e builds: voiceflow --headless | ptt start --audio-file <wav>
              voiceflow e2e call <command> ['<json>'] [--out <file>]
              voiceflow e2e wait <Event> [--contains <s>]... [--since <line>] [--timeout <s>]";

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
    /// `voiceflow --headless`: no tray, windows, hotkeys, mic, cues, media pause or `.desktop` write; delivery goes
    /// to `$VOICEFLOW_DATA_DIR/e2e/delivered.txt`.
    #[cfg(feature = "e2e")]
    Headless,
    /// `voiceflow e2e call <command> ['<json args>'] [--out <file>]`: runs the command's handler in the instance that
    /// owns `$VOICEFLOW_DATA_DIR` and prints `{"ok": ..}` or `{"err": ..}` (also written to `out` when given).
    #[cfg(feature = "e2e")]
    E2eCall {
        command: String,
        args: String,
        out: Option<PathBuf>,
    },
    /// `voiceflow e2e wait <EventName> [--contains <s>]... [--since <line>] [--timeout <s>]`: blocks until a line of
    /// `$VOICEFLOW_DATA_DIR/e2e/events.jsonl` after line `since` names the event and contains every `<s>`, prints it.
    #[cfg(feature = "e2e")]
    E2eWait {
        event: String,
        contains: Vec<String>,
        since: usize,
        timeout_s: u64,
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
        ["--headless"] => Ok(Cli::Headless),
        #[cfg(feature = "e2e")]
        ["e2e", "call", command, rest @ ..] => parse_e2e_call(command, rest),
        #[cfg(feature = "e2e")]
        ["e2e", "wait", event, rest @ ..] => parse_e2e_wait(event, rest),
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

#[cfg(feature = "e2e")]
fn parse_e2e_call(command: &str, rest: &[&str]) -> Result<Cli, String> {
    let (args, out) = match rest {
        [] => ("{}", None),
        ["--out", out] => ("{}", Some(PathBuf::from(out))),
        [json] => (*json, None),
        [json, "--out", out] => (*json, Some(PathBuf::from(out))),
        _ => return Err(format!("unexpected arguments: {}", rest.join(" "))),
    };
    Ok(Cli::E2eCall { command: command.to_string(), args: args.to_string(), out })
}

#[cfg(feature = "e2e")]
fn parse_e2e_wait(event: &str, rest: &[&str]) -> Result<Cli, String> {
    if event.starts_with("--") {
        return Err("e2e wait needs an event name first".into());
    }
    let (mut contains, mut since, mut timeout_s) = (Vec::new(), 0usize, 60u64);
    let mut it = rest.iter();
    while let Some(&arg) = it.next() {
        let value = it.next().copied().ok_or_else(|| format!("{arg} needs a value"))?;
        match arg {
            "--contains" => contains.push(value.to_string()),
            "--since" => since = value.parse().map_err(|_| format!("--since takes a line number, got '{value}'"))?,
            "--timeout" => timeout_s = value.parse().map_err(|_| format!("--timeout takes seconds, got '{value}'"))?,
            other => return Err(format!("unknown option '{other}'")),
        }
    }
    Ok(Cli::E2eWait { event: event.to_string(), contains, since, timeout_s })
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
    fn e2e_commands_need_the_e2e_feature() {
        for s in ["--headless", "e2e call get_settings", "e2e wait PhaseEvent"] {
            assert_eq!(p(s).is_ok(), cfg!(feature = "e2e"), "{s}");
        }
    }

    #[cfg(feature = "e2e")]
    #[test]
    fn parses_e2e_commands() {
        assert_eq!(p("--headless"), Ok(Cli::Headless));
        let call = |c: &str, a: &str, o: Option<&str>| {
            Ok(Cli::E2eCall { command: c.into(), args: a.into(), out: o.map(PathBuf::from) })
        };
        assert_eq!(p("e2e call get_settings"), call("get_settings", "{}", None));
        assert_eq!(p("e2e call stats --out /tmp/o.json"), call("stats", "{}", Some("/tmp/o.json")));
        assert_eq!(p(r#"e2e call recording_get {"id":1}"#), call("recording_get", r#"{"id":1}"#, None));
        assert_eq!(
            p(r#"e2e call recording_get {"id":1} --out /tmp/o"#),
            call("recording_get", r#"{"id":1}"#, Some("/tmp/o"))
        );
        assert!(p("e2e call stats {} --out").is_err());
        assert!(p("e2e call stats {} extra").is_err());
        assert_eq!(
            p("e2e wait JobEvent --contains Done --contains Transcribe --since 12 --timeout 90"),
            Ok(Cli::E2eWait {
                event: "JobEvent".into(),
                contains: vec!["Done".into(), "Transcribe".into()],
                since: 12,
                timeout_s: 90,
            })
        );
        assert_eq!(
            p("e2e wait PhaseEvent"),
            Ok(Cli::E2eWait { event: "PhaseEvent".into(), contains: vec![], since: 0, timeout_s: 60 })
        );
        assert!(p("e2e wait --since 3").is_err());
        assert!(p("e2e wait PhaseEvent --since x").is_err());
        assert!(p("e2e wait PhaseEvent --timeout").is_err());
        assert!(p("e2e wait PhaseEvent --bogus 1").is_err());
    }

    #[test]
    fn forwarded_argv_drops_the_executable() {
        let argv = vec!["/usr/bin/voiceflow".to_string(), "ptt".into(), "stop".into()];
        assert_eq!(parse_forwarded(&argv), Ok(Cli::Ptt { action: PttAction::Stop, audio_file: None }));
    }
}
