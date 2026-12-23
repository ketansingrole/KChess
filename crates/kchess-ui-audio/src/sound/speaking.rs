use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::channel::oneshot;
use rodio::buffer::SamplesBuffer;
use rodio::source::Amplify;
use rodio::{ChannelCount, SampleRate, Source};

pub(super) struct Speaking {
    words: Amplify<SamplesBuffer>,
    cut_off: Arc<AtomicBool>,
    _ended_when_dropped: oneshot::Sender<()>,
}

pub(crate) struct Playing {
    cut_off: Arc<AtomicBool>,
    ended: oneshot::Receiver<()>,
}

impl Speaking {
    pub(super) fn new(samples: Vec<f32>, rate: u32, volume: f32) -> Option<(Self, Playing)> {
        let words = SamplesBuffer::new(NonZero::<u16>::MIN, NonZero::new(rate)?, samples);
        let cut_off = Arc::new(AtomicBool::new(false));
        let (sender, ended) = oneshot::channel();
        let speaking = Speaking {
            words: words.amplify(volume),
            cut_off: cut_off.clone(),
            _ended_when_dropped: sender,
        };
        Some((speaking, Playing { cut_off, ended }))
    }
}

impl Playing {
    pub(crate) async fn finished(mut self) {
        let _ = (&mut self.ended).await;
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.cut_off.store(true, Ordering::Release);
    }
}

impl Iterator for Speaking {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.cut_off.load(Ordering::Acquire) {
            return None;
        }
        self.words.next()
    }
}

impl Source for Speaking {
    fn current_span_len(&self) -> Option<usize> {
        self.words.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.words.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.words.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.words.total_duration()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt as _;

    #[test]
    fn letting_go_of_the_words_cuts_them_off() {
        let (mut speaking, playing) = Speaking::new(vec![0.5; 100], 16_000, 0.5).unwrap();
        assert_eq!(speaking.next(), Some(0.25));
        drop(playing);
        assert_eq!(speaking.next(), None);
    }

    #[test]
    fn the_words_end_when_the_device_lets_go_of_them() {
        let (speaking, playing) = Speaking::new(vec![0.5; 100], 16_000, 1.).unwrap();
        let mut finished = Box::pin(playing.finished());
        assert!((&mut finished).now_or_never().is_none());
        assert_eq!(speaking.count(), 100);
        assert!(finished.now_or_never().is_some());
    }
}
