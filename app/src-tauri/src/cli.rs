//! The subcommands of CONTRACTS §1.

use std::path::PathBuf;

pub const USAGE: &str = "usage: voiceflow [ptt start|stop|toggle|cancel] [doctor [--json]]";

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
