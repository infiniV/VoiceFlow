//! VoiceFlow's own sounds, made by `scripts/gen-cues.py` and played in-process (no desktop sound theme).

use vf_core::Cue;

fn wav(cue: Cue) -> &'static [u8] {
    match cue {
        Cue::Start => include_bytes!("../../cues/start.wav"),
        Cue::Stop => include_bytes!("../../cues/stop.wav"),
        Cue::Cancel => include_bytes!("../../cues/nothing.wav"),
        Cue::Error => include_bytes!("../../cues/needs-you.wav"),
    }
}

pub fn play(cue: Cue) {
    vf_audio::playback::play_wav(wav(cue));
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUES: [Cue; 4] = [Cue::Start, Cue::Stop, Cue::Cancel, Cue::Error];

    fn pcm(cue: Cue) -> (Vec<[f32; 2]>, usize) {
        let (pcm, rate) = vf_audio::playback::decode_wav(wav(cue)).unwrap();
        (pcm, rate as usize)
    }

    fn power(x: impl Iterator<Item = f32>) -> f32 {
        x.map(|v| v * v).sum()
    }

    /// How long each note stays within 12 dB of the loudest moment, in ms.
    fn notes(cue: Cue) -> Vec<usize> {
        let (pcm, rate) = pcm(cue);
        let loud: Vec<f32> = pcm.chunks_exact(rate / 100).map(|c| power(c.iter().flatten().copied())).collect();
        let near = loud.iter().fold(0f32, |m, v| m.max(*v)) / 10f32.powf(1.2);
        loud.chunk_by(|a, b| (*a >= near) == (*b >= near)).filter(|r| r[0] >= near).map(|r| r.len() * 10).collect()
    }

    /// 90 Hz and below: two one-pole filters.
    fn bass(pcm: &[[f32; 2]], rate: usize) -> Vec<[f32; 2]> {
        let k = 1.0 - (-2.0 * std::f32::consts::PI * 90.0 / rate as f32).exp();
        let mut state = [[0f32; 2]; 2];
        pcm.iter()
            .map(|frame| {
                let mut x = *frame;
                for s in &mut state {
                    for ear in 0..2 {
                        s[ear] += k * (x[ear] - s[ear]);
                        x[ear] = s[ear];
                    }
                }
                x
            })
            .collect()
    }

    #[test]
    fn cues_can_be_told_apart_without_hearing_their_pitch() {
        let [start, stop, cancel, error] = CUES.map(notes);
        assert_eq!([start.len(), stop.len(), cancel.len(), error.len()], [1, 2, 2, 3], "how many notes");
        assert!(stop[1] * 2 >= stop[0] * 3, "short, long: {stop:?}");
        assert!(cancel[0].abs_diff(cancel[1]) <= 20, "two equal notes: {cancel:?}");
        assert!(error[2] >= error[0] * 2 && error[2] >= error[1] * 2, "short, short, long: {error:?}");
        let secs = CUES.map(|c| pcm(c).0.len() as f32 / pcm(c).1 as f32);
        assert!(secs[0] < secs[2] && secs[2] < secs[1] && secs[1] < secs[3] && secs[3] < 1.3, "{secs:?}");
    }

    #[test]
    fn cues_are_stereo_with_the_bass_in_the_middle_and_unclipped() {
        for cue in CUES {
            // The approved files, no larger: the longest is 109,412 bytes.
            assert!(wav(cue).len() < 110_000, "{cue:?} is {} bytes", wav(cue).len());
            let (pcm, rate) = pcm(cue);
            let peak = pcm.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            assert!((0.05..0.5).contains(&peak), "{cue:?} peaks at {peak}");
            assert!(pcm.iter().any(|[l, r]| (l - r).abs() > 0.01), "{cue:?} is the same in both ears");
            let sides = |x: &[[f32; 2]]| power(x.iter().map(|[l, r]| (l - r) / 2.0));
            let middle = |x: &[[f32; 2]]| power(x.iter().map(|[l, r]| (l + r) / 2.0));
            let low = bass(&pcm, rate);
            // A sound in one ear only would give 1.
            assert!(sides(&low) < middle(&low) * 0.08, "{cue:?}: the bass is not in the middle");
        }
    }
}
