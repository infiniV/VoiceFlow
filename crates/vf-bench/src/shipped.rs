//! Clips through the shipped worker loop (`vf_stt::worker::serve`), as the app drives it but without waiting for real
//! time, so the policy simulator can be checked against it.
use crate::{Row, ms, read};
use anyhow::{Result, anyhow, bail};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use vf_core::{ComputePref, ModelFamily, ModelId, ModelRole, ModelSpec, SessionId, SttOptions};
use vf_stt::protocol::{self, Request, Response};

struct PipeIn(Receiver<Vec<u8>>, Vec<u8>);
struct PipeOut(Sender<Vec<u8>>);

impl Read for PipeIn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            match self.0.recv() {
                Ok(b) => self.1 = b,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.1.len());
        buf[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

impl Write for PipeOut {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.send(buf.to_vec()).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn run(clips: &[(&str, &str, &Path)], model: &str, gpu: bool, out: &mut impl Write) -> Result<()> {
    let (to_worker, worker_in) = channel();
    let (worker_out, from_worker) = channel();
    std::thread::spawn(move || vf_stt::serve_with_engine(PipeIn(worker_in, Vec::new()), PipeOut(worker_out)));
    let (mut tx, mut rx) = (PipeOut(to_worker), PipeIn(from_worker, Vec::new()));
    let mut ask = |r: Request, want_reply: bool| -> Result<Option<Response>> {
        protocol::write_frame(&mut tx, &r)?;
        while want_reply {
            let body = protocol::read_frame(&mut rx)?.ok_or_else(|| anyhow!("worker closed"))?;
            match protocol::decode::<Response>(&body)? {
                Response::Partial { .. } | Response::Progress(_) => {}
                Response::Error { message, .. } => bail!("{message}"),
                r => return Ok(Some(r)),
            }
        }
        Ok(None)
    };
    let spec = ModelSpec {
        id: ModelId("custom:bench".into()),
        name: "bench".into(),
        family: ModelFamily::CohereTranscribe,
        file: model.into(),
        url: String::new(),
        mirror: None,
        bytes: 0,
        sha256: String::new(),
        languages: vec![],
        vocabulary: false,
        word_timestamps: false,
        role: ModelRole::Default,
        gpu_recommended: false,
    };
    let compute = if gpu { ComputePref::Auto } else { ComputePref::Cpu };
    ask(Request::Load { spec, path: model.into(), compute }, true)?;
    for (i, (id, set, audio)) in clips.iter().enumerate() {
        let s = SessionId(i as u64 + 1);
        let pcm = read(audio)?;
        ask(Request::Begin { s, opts: SttOptions::default() }, false)?;
        for c in pcm.chunks(1600) {
            ask(Request::Push { s, pcm: c.to_vec() }, false)?;
        }
        let mut row = Row { id: id.to_string(), set: set.to_string(), audio_ms: ms(pcm.len()), ..Default::default() };
        match ask(Request::Finish { s }, true) {
            Ok(Some(Response::Final(r))) => {
                row.text = r.text;
                row.decode_ms = r.timings.decode_ms as f64;
                row.cuts_ms = r.segments.iter().map(|s| s.end_ms).collect();
                row.decodes = r.segments.len();
            }
            Ok(_) => bail!("unexpected reply"),
            Err(e) => row.error = Some(e.to_string()),
        }
        writeln!(out, "{}", serde_json::to_string(&row)?)?;
    }
    out.flush()?;
    Ok(())
}
