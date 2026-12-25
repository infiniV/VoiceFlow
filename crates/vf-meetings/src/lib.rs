//! Meeting recorder (pause/resume on a monotonic clock, L = mic / R = loopback), crash recovery, the job queue,
//! Me/Them merge and export.

mod clock;
mod jobs;
mod pieces;
mod recorder;
mod recover;
mod transcript;
mod wav;

pub use clock::{Clock, MonotonicClock};
pub use jobs::{Job, JobOutput, JobQueue, JobUpdate, Speech};
pub use pieces::forget_pieces;
pub use recorder::{Finished, Recorder};
pub use recover::{Recovered, recover};
pub use transcript::{channels_for, export, merge_channels};
pub use wav::{WavInfo, read_wav_info};
