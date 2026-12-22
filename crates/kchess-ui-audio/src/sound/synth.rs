use std::f32::consts::TAU;

pub(super) const RATE: u32 = 44_100;

const PEAK: f32 = 0.6;

const REPEATABLE_NOISE_SEED: u32 = 0x9E37_79B9;

struct Note {
    freq: f32,
    start: f32,
    length: f32,
}

const fn note(freq: f32, start: f32, length: f32) -> Note {
    Note {
        freq,
        start,
        length,
    }
}

fn notes(notes: &[Note]) -> Vec<f32> {
    let end = notes
        .iter()
        .map(|note| note.start + note.length)
        .fold(0., f32::max);
    let mut samples = vec![0.; seconds(end)];
    for note in notes {
        let first = seconds(note.start);
        for (i, sample) in samples[first..first + seconds(note.length)]
            .iter_mut()
            .enumerate()
        {
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.005).min(1.);
            let fade = (-t * 5. / note.length).exp();
            let phase = TAU * note.freq * t;
            let bell = phase.sin() + 0.3 * (2. * phase).sin();
            *sample += attack * fade * bell;
        }
    }
    samples
}

fn seconds(seconds: f32) -> usize {
    (seconds * RATE as f32).round() as usize
}

fn normalized(mut samples: Vec<f32>) -> Vec<f32> {
    let loudest = samples.iter().map(|s| s.abs()).fold(0., f32::max);
    if loudest > 0. {
        for sample in &mut samples {
            *sample *= PEAK / loudest;
        }
    }
    samples
}

pub(super) fn victory() -> Vec<f32> {
    normalized(notes(&[
        note(523.25, 0., 0.3),
        note(659.25, 0.09, 0.3),
        note(783.99, 0.18, 0.3),
        note(1046.5, 0.27, 0.6),
    ]))
}

pub(super) fn defeat() -> Vec<f32> {
    normalized(notes(&[
        note(392.0, 0., 0.35),
        note(311.13, 0.14, 0.35),
        note(261.63, 0.28, 0.7),
    ]))
}

pub(super) fn draw() -> Vec<f32> {
    normalized(notes(&[note(587.33, 0., 0.35), note(783.99, 0.16, 0.55)]))
}

pub(super) fn berserk() -> Vec<f32> {
    let length = 0.22;
    let mut phase = 0f32;
    let samples = (0..seconds(length))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let progress = t / length;
            phase += TAU * (220. + 880. * progress * progress) / RATE as f32;
            let square_buzz = phase.sin() + (3. * phase).sin() / 3. + (5. * phase).sin() / 5.;
            let envelope = (t / 0.01).min(1.) * (1. - progress).powf(0.6);
            square_buzz * envelope
        })
        .collect();
    normalized(samples)
}

pub(super) fn explosion() -> Vec<f32> {
    let length = 0.6;
    let mut state = REPEATABLE_NOISE_SEED;
    let mut low_passed = 0f32;
    let samples = (0..seconds(length))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let noise = state as f32 / u32::MAX as f32 * 2. - 1.;
            let falling_cutoff = 0.5 * (-t * 6.).exp() + 0.02;
            low_passed += falling_cutoff * (noise - low_passed);
            let thump = (TAU * 55. * t).sin() * (-t * 9.).exp();
            let envelope = (t / 0.003).min(1.) * (-t * 7.).exp();
            envelope * (low_passed * 2.5) + thump
        })
        .collect();
    normalized(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_made_clip_is_short_and_bounded() {
        for (name, clip) in [
            ("victory", victory()),
            ("defeat", defeat()),
            ("draw", draw()),
            ("berserk", berserk()),
            ("explosion", explosion()),
        ] {
            let loudest = clip.iter().map(|s| s.abs()).fold(0., f32::max);
            assert!((loudest - PEAK).abs() < 1e-4, "{name} peaks at {loudest}");
            let length = clip.len() as f32 / RATE as f32;
            assert!((0.1..=1.).contains(&length), "{name} lasts {length} s");
        }
    }

    #[test]
    fn the_explosion_is_the_same_every_time() {
        assert_eq!(explosion(), explosion());
    }
}
