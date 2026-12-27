//! One visit clock and one rendered timeline, with the original two input channels retained.
//! Native callers synchronize and resample both feeds to 16 kHz before submitting them.
use std::{collections::VecDeque, path::Path};

use crate::{
    Result,
    segmenter::{FRAME_SAMPLES, HISTORY_MS, Segmenter, SegmenterConfig, SpeechSegment},
    vad::{SpeechDetector, silero::SileroDetector},
};
use zeroize::Zeroizing;

const WINDOW: usize = 8 * FRAME_SAMPLES;
const LAG: usize = 4096;
const FADE: f32 = 160.0;

pub struct DualSpeech {
    pub rendered: SpeechSegment,
    pub first: Zeroizing<Vec<f32>>,
    pub second: Zeroizing<Vec<f32>>,
}

pub struct DualVisitStream {
    detectors: [SileroDetector; 2],
    segmenter: Segmenter,
    pending: Zeroizing<Vec<[f32; 2]>>,
    stems: VecDeque<[f32; 2]>,
    stem_begin: u64,
    seen: usize,
    consumed: usize,
    keep: usize,
    mixer: Mixer,
}

impl DualVisitStream {
    pub fn open(path: &Path) -> Result<Self> {
        let config = SegmenterConfig::default();
        let keep = (config.max_segment_ms + HISTORY_MS + 8_000) as usize * 16;
        Ok(Self {
            detectors: [SileroDetector::load(path)?, SileroDetector::load(path)?],
            segmenter: Segmenter::new(config),
            pending: Zeroizing::new(vec![[0.0; 2]; LAG]),
            stems: VecDeque::new(), stem_begin: 0, seen: 0, consumed: 0, keep,
            mixer: Mixer::default(),
        })
    }

    pub fn push(&mut self, first: &[f32], second: &[f32], flush: bool) -> Vec<DualSpeech> {
        assert_eq!(first.len(), second.len());
        self.pending.extend(first.iter().zip(second).map(|(&a, &b)| [a, b]));
        self.seen += first.len();
        if flush {
            let remaining = self.seen - self.consumed;
            self.pending.resize(remaining.next_multiple_of(WINDOW) + 2 * LAG, [0.0; 2]);
        }
        let mut result = Vec::new();
        while self.pending.len() >= WINDOW + 2 * LAG && self.consumed < self.seen {
            let window = &self.pending[..WINDOW + 2 * LAG];
            let raw = &window[LAG..LAG + WINDOW];
            let a = Zeroizing::new(raw.iter().map(|frame| frame[0]).collect::<Vec<_>>());
            let b = Zeroizing::new(raw.iter().map(|frame| frame[1]).collect::<Vec<_>>());
            let speech_a = self.detectors[0].push(&a);
            let speech_b = self.detectors[1].push(&b);
            let mixed = self.mixer.render(window);
            self.stems.extend(raw.iter().copied());
            for (index, frame) in mixed.chunks_exact(FRAME_SAMPLES).enumerate() {
                for clip in self.segmenter.push_frame(frame, speech_a[index].max(speech_b[index])) {
                    result.push(self.clip(clip));
                }
            }
            self.pending.drain(..WINDOW);
            self.consumed = (self.consumed + WINDOW).min(self.seen);
            while self.stems.len() > self.keep {
                self.stems.pop_front();
                self.stem_begin += 1;
            }
        }
        if flush {
            for clip in self.segmenter.flush() { result.push(self.clip(clip)); }
        }
        result
    }

    fn clip(&self, mut rendered: SpeechSegment) -> DualSpeech {
        let length = rendered.samples.len().min(self.seen.saturating_sub(rendered.start_sample as usize));
        rendered.samples.truncate(length);
        let offset = (rendered.start_sample - self.stem_begin) as usize;
        let (first, second) = self.stems.iter().skip(offset).take(length).map(|s| (s[0], s[1])).unzip();
        DualSpeech { rendered, first: Zeroizing::new(first), second: Zeroizing::new(second) }
    }
}

struct Mixer {
    delay: i32,
    chosen: usize,
    was_duplicate: bool,
    gains: [f32; 2],
}

impl Default for Mixer {
    fn default() -> Self { Self { delay: 0, chosen: 0, was_duplicate: false, gains: [0.0, 0.0] } }
}

impl Mixer {
    fn render(&mut self, window: &[[f32; 2]]) -> Zeroizing<Vec<f32>> {
        let mut best = (self.delay, correlation(window, self.delay, 4));
        for lag in (-(LAG as i32)..=LAG as i32).step_by(32) {
            let score = correlation(window, lag, 12);
            if score > best.1 { best = (lag, score); }
        }
        let coarse = best.0;
        best.1 = correlation(window, best.0, 4);
        for lag in (coarse - 28).max(-(LAG as i32))..=(coarse + 28).min(LAG as i32) {
            let score = correlation(window, lag, 4);
            if score > best.1 { best = (lag, score); }
        }
        let duplicate = best.1 > if self.was_duplicate { 0.80 } else { 0.87 };
        if duplicate { self.delay = best.0; }
        let first = quality(window, 0, 0);
        let second = quality(window, 1, self.delay);
        if duplicate {
            let stronger = usize::from(second > first);
            if !self.was_duplicate || (first - second).abs() > 0.20 * first.max(second) {
                self.chosen = stronger;
            }
        }
        self.was_duplicate = duplicate;
        let target = if duplicate {
            if self.chosen == 0 { [1.0, 0.0] } else { [0.0, best.1.signum()] }
        } else if first < second * 0.03 {
            [0.0, 1.0]
        } else if second < first * 0.03 {
            [1.0, 0.0]
        } else {
            [0.70, 0.70]
        };
        Zeroizing::new((0..WINDOW).map(|i| {
            for (gain, target) in self.gains.iter_mut().zip(target) { *gain += (target - *gain) / FADE; }
            let at = LAG + i;
            let other = (at as i32 + self.delay) as usize;
            (window[at][0] * self.gains[0] + window[other][1] * self.gains[1]).clamp(-1.0, 1.0)
        }).collect())
    }
}

fn correlation(window: &[[f32; 2]], lag: i32, stride: usize) -> f32 {
    let mut ab = 0.0;
    let mut aa = 0.0;
    let mut bb = 0.0;
    for i in (16..WINDOW).step_by(stride) {
        let a = LAG + i;
        let b = (a as i32 + lag) as usize;
        let x = window[a][0] - window[a - 16][0];
        let y = window[b][1] - window[b - 16][1];
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa.min(bb) < 1e-5 { return 0.0; }
    ab / (aa * bb).sqrt()
}

fn quality(window: &[[f32; 2]], channel: usize, lag: i32) -> f32 {
    let start = (LAG as i32 + lag) as usize;
    let signal = &window[start..start + WINDOW];
    let energy: f32 = signal.iter().map(|sample| sample[channel].powi(2)).sum();
    let clipped = signal.iter().filter(|sample| sample[channel].abs() >= 0.98).count() as f32;
    (energy / WINDOW as f32).sqrt() / (1.0 + 30.0 * clipped / WINDOW as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(i: usize, seed: u32) -> f32 {
        let bits = (i as u32).wrapping_add(seed).wrapping_mul(2_654_435_761);
        let bits = (bits ^ (bits >> 13)).wrapping_mul(2_246_822_519);
        (bits as i32 as f32 / i32::MAX as f32) * 0.2
    }

    #[test]
    fn delayed_duplicate_uses_one_feed_and_distinct_audio_uses_both() {
        let size = WINDOW + 2 * LAG;
        let delay = 1536;
        let duplicate = (0..size).map(|i| [noise(i, 0), noise(i.saturating_sub(delay), 0) * 0.6]).collect::<Vec<_>>();
        let mut mix = Mixer::default();
        let rendered = mix.render(&duplicate);
        assert!(mix.was_duplicate);
        assert_eq!(mix.delay, delay as i32);
        assert!((rendered[WINDOW - 1] - duplicate[LAG + WINDOW - 1][0]).abs() < 0.001);

        let independent = (0..size).map(|i| [noise(i, 11), noise(i, 21)]).collect::<Vec<_>>();
        let mut mix = Mixer::default();
        let rendered = mix.render(&independent);
        assert!(!mix.was_duplicate);
        let expected = (independent[LAG + WINDOW - 1][0] + independent[LAG + WINDOW - 1][1]) * 0.7;
        assert!((rendered[WINDOW - 1] - expected).abs() < 0.001);
    }
}
