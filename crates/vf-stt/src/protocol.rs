//! Length-prefixed (u32 LE) postcard frames. stdout carries frames only; stderr carries logs.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use vf_core::{Channel, ComputePref, EngineInfo, ModelSpec, SessionId, SttOptions, SttResult};

/// Frames larger than this are refused as corrupt (an hour of f32 PCM is ~230 MB; pushes are small).
pub const MAX_FRAME: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Load { spec: ModelSpec, path: PathBuf, compute: ComputePref },
    Begin { s: SessionId, opts: SttOptions },
    Push { s: SessionId, pcm: Vec<f32> },
    Finish { s: SessionId },
    Cancel { s: SessionId },
    File { wav: PathBuf, ch: Channel, opts: SttOptions },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Loaded(EngineInfo),
    Partial { s: SessionId, text: String },
    Final(SttResult),
    Progress(f32),
    Error { message: String, gpu_fault: bool },
}

/// Serializes `msg` as one frame: u32 LE length, then the postcard bytes.
pub fn encode<T: Serialize>(msg: &T) -> io::Result<Vec<u8>> {
    let body = postcard::to_stdvec(msg).map_err(io::Error::other)?;
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

pub fn decode<T: DeserializeOwned>(body: &[u8]) -> io::Result<T> {
    postcard::from_bytes(body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write_frame<T: Serialize>(w: &mut (impl Write + ?Sized), msg: &T) -> io::Result<()> {
    w.write_all(&encode(msg)?)?;
    w.flush()
}

/// Reads one frame body; `Ok(None)` on a clean EOF before the length prefix.
pub fn read_frame(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("frame of {len} bytes")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(Some(body))
}

pub async fn read_frame_async(r: &mut (impl tokio::io::AsyncRead + Unpin)) -> io::Result<Option<Vec<u8>>> {
    use tokio::io::AsyncReadExt;
    let mut len = [0u8; 4];
    match r.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("frame of {len} bytes")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    Ok(Some(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{Language, ModelFamily, ModelId, ModelRole, SttTimings, TimedText};

    fn spec() -> ModelSpec {
        ModelSpec {
            id: ModelId("cohere-2-nano-q4".into()),
            name: "Cohere".into(),
            family: ModelFamily::CohereTranscribe,
            file: "m.gguf".into(),
            url: "https://example.com/m.gguf".into(),
            mirror: Some("https://mirror.example.com/m.gguf".into()),
            bytes: 42,
            sha256: "ab".repeat(32),
            languages: vec!["en".into(), "de".into()],
            vocabulary: true,
            word_timestamps: false,
            role: ModelRole::LowRam,
            gpu_recommended: false,
        }
    }

    #[test]
    fn every_message_round_trips_through_a_frame() {
        let opts = SttOptions {
            language: Language::Code("de".into()),
            vocabulary: vec!["Tauri".into()],
            word_timestamps: true,
        };
        let requests = vec![
            Request::Load { spec: spec(), path: "/m/m.gguf".into(), compute: ComputePref::Gpu },
            Request::Begin { s: SessionId(7), opts: opts.clone() },
            Request::Push { s: SessionId(7), pcm: vec![0.0, -0.5, 0.25, f32::MIN_POSITIVE] },
            Request::Finish { s: SessionId(7) },
            Request::Cancel { s: SessionId(7) },
            Request::File { wav: "/r/a.wav".into(), ch: Channel::Right, opts },
            Request::Shutdown,
        ];
        let responses = vec![
            Response::Loaded(EngineInfo { model: spec().id, backend: "vulkan:RTX 3060".into(), load_ms: 900 }),
            Response::Partial { s: SessionId(7), text: "hello".into() },
            Response::Final(SttResult {
                text: "hello world".into(),
                language: Some("en".into()),
                segments: vec![TimedText { start_ms: 0, end_ms: 1200, text: "hello world".into() }],
                timings: SttTimings { audio_ms: 1200, decode_ms: 300, tail_ms: 120 },
            }),
            Response::Progress(0.5),
            Response::Error { message: "boom".into(), gpu_fault: true },
        ];
        let mut stream = Vec::new();
        for r in &requests {
            write_frame(&mut stream, r).unwrap();
        }
        for r in &responses {
            write_frame(&mut stream, r).unwrap();
        }
        let mut cursor = std::io::Cursor::new(stream);
        for r in &requests {
            let body = read_frame(&mut cursor).unwrap().unwrap();
            assert_eq!(&decode::<Request>(&body).unwrap(), r);
        }
        for r in &responses {
            let body = read_frame(&mut cursor).unwrap().unwrap();
            assert_eq!(&decode::<Response>(&body).unwrap(), r);
        }
        assert!(read_frame(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn oversized_and_truncated_frames_are_errors() {
        let mut big = Vec::new();
        big.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(read_frame(&mut std::io::Cursor::new(big)).is_err());
        let mut frame = encode(&Request::Shutdown).unwrap();
        frame.extend_from_slice(&10u32.to_le_bytes());
        frame.extend_from_slice(&[1, 2]);
        let mut cursor = std::io::Cursor::new(frame);
        assert!(read_frame(&mut cursor).unwrap().is_some());
        assert!(read_frame(&mut cursor).is_err());
    }
}
